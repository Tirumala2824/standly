"""Core ModelProvider protocol, explicit ProviderRegistry, and shared prompt helpers.

Mirrors the explicit registration style in `ai-service/app/skills/base.py`.
Prompts deliberately contain NO performance scoring, ranking, or disciplinary instructions
(CLAUDE.md rule 3).
"""
from __future__ import annotations

import logging
import re
from collections.abc import AsyncIterator, Awaitable, Callable
from contextlib import asynccontextmanager
from contextvars import ContextVar, Token
from typing import Protocol, runtime_checkable

import httpx

from ..config import Settings

logger = logging.getLogger("standly.ai.providers")

LLMFn = Callable[[str, str], str]
AsyncLLMFn = Callable[[str, str], Awaitable[str]]

DEFAULT_HTTP_LIMITS = httpx.Limits(
    max_connections=100,
    max_keepalive_connections=50,
    keepalive_expiry=30.0,
)

_shared_http_client: httpx.AsyncClient | None = None
_request_http_client: ContextVar[httpx.AsyncClient | None] = ContextVar(
    "standly_llm_http_client", default=None
)


def create_http_client(
    *,
    timeout: float | None = None,
    limits: httpx.Limits | None = None,
) -> httpx.AsyncClient:
    """Create a configured httpx.AsyncClient for outbound LLM provider calls."""
    return httpx.AsyncClient(
        limits=limits if limits is not None else DEFAULT_HTTP_LIMITS,
        timeout=httpx.Timeout(timeout) if timeout is not None else httpx.Timeout(15.0),
    )


def set_shared_http_client(client: httpx.AsyncClient | None) -> None:
    """Register or clear the process-wide lifespan-managed httpx.AsyncClient."""
    global _shared_http_client
    _shared_http_client = client


def clear_shared_http_client(client: httpx.AsyncClient) -> None:
    """Clear the process-wide shared client only if it still references `client`."""
    global _shared_http_client
    if _shared_http_client is client:
        _shared_http_client = None


def set_request_http_client(client: httpx.AsyncClient | None) -> Token[httpx.AsyncClient | None]:
    """Bind a request-scoped httpx.AsyncClient to the current async task context."""
    return _request_http_client.set(client)


def reset_request_http_client(token: Token[httpx.AsyncClient | None]) -> None:
    """Restore the previous request-scoped httpx.AsyncClient context."""
    _request_http_client.reset(token)


def get_shared_http_client() -> httpx.AsyncClient | None:
    """Return the active request-scoped or lifespan-managed httpx.AsyncClient, if open."""
    req_client = _request_http_client.get()
    if req_client is not None and not req_client.is_closed:
        return req_client
    if _shared_http_client is not None and not _shared_http_client.is_closed:
        return _shared_http_client
    return None


@asynccontextmanager
async def resolve_http_client(
    http_client: httpx.AsyncClient | None = None,
    *,
    timeout: float | None = None,
) -> AsyncIterator[httpx.AsyncClient]:
    """Yield an explicit or shared lifespan AsyncClient, or a transient client if none is active."""
    if http_client is not None and not http_client.is_closed:
        yield http_client
        return
    shared = get_shared_http_client()
    if shared is not None and not shared.is_closed:
        yield shared
        return
    async with create_http_client(timeout=timeout) as transient:
        yield transient

_JSON_FENCE_RE = re.compile(r"^\s*```(?:json)?\s*\n?(.*?)\n?\s*```\s*$", re.DOTALL | re.IGNORECASE)

_SYSTEM_PROMPT = (
    "You extract a structured daily standup update from a redacted engineering standup transcript. "
    "Return ONLY a single valid JSON object with no markdown fences or extra commentary. "
    "Use these exact keys:\n"
    '- "employee_name": string (name of the speaker)\n'
    '- "yesterday_update": string or null (factual summary of completed or attempted work)\n'
    '- "previous_commitment_status": one of "completed", "in_progress", "not_completed", "unknown"\n'
    '- "today_plan": string or null (planned tasks for today)\n'
    '- "blockers": array of strings (explicit blockers or impediments)\n'
    '- "dependencies": array of strings (only teammates explicitly blocking progress; never casual mentions)\n'
    '- "uncertain_dependencies": array of strings (ambiguous or non-blocking teammate mentions)\n'
    '- "expected_date": ISO YYYY-MM-DD string or null\n'
    '- "notes": string or null\n'
    "Only summarize factual standup status, blockers, and dependencies."
)


class ProviderError(RuntimeError):
    """Raised when a model provider fails a request or returns an unusable payload.

    Error messages MUST remain sanitized and never include transcripts, PII, or API keys.
    """


class ProviderNotFoundError(LookupError):
    """Raised when a requested model provider name is not registered."""


@runtime_checkable
class ModelProvider(Protocol):
    """Protocol implemented by all Standly extraction model providers."""

    @property
    def name(self) -> str:
        """Unique provider identifier (e.g. 'rules', 'openai', 'gemini', 'anthropic')."""
        ...

    async def extract_json(
        self,
        transcript: str,
        employee_name: str,
        settings: Settings,
        *,
        known_names: list[str] | None = None,
        today: str | None = None,
        http_client: httpx.AsyncClient | None = None,
    ) -> str | None:
        """Return a JSON string conforming to ExtractedUpdate, or None to defer to rules."""
        ...


def build_system_prompt() -> str:
    return _SYSTEM_PROMPT


def build_user_prompt(
    redacted_transcript: str,
    employee_name: str,
    *,
    known_names: list[str] | None = None,
    today: str | None = None,
) -> str:
    lines = [f"Employee: {employee_name}"]
    if today:
        lines.append(f"Date: {today}")
    if known_names:
        lines.append(f"Known teammates: {', '.join(known_names)}")
    lines.append("Redacted transcript:")
    lines.append(redacted_transcript)
    return "\n".join(lines)


def strip_json_fences(text: str) -> str:
    match = _JSON_FENCE_RE.match(text)
    return match.group(1).strip() if match else text.strip()


class ProviderRegistry:
    """Explicit registry for ModelProvider adapters."""

    def __init__(self) -> None:
        self._providers: dict[str, ModelProvider] = {}

    def register(self, provider: ModelProvider) -> ModelProvider:
        key = provider.name.strip().lower()
        self._providers[key] = provider
        return provider

    def get(self, name: str) -> ModelProvider:
        key = name.strip().lower()
        provider = self._providers.get(key)
        if provider is None:
            raise ProviderNotFoundError(f"provider '{key}' not found")
        return provider

    def list_providers(self) -> list[str]:
        return sorted(self._providers.keys())

    def resolve(self, settings: Settings) -> ModelProvider:
        target = settings.resolved_llm_provider
        provider = self._providers.get(target)
        if provider is None:
            logger.warning("unknown llm_provider=%s, falling back to rules", target)
            return self.get("rules")
        return provider


registry = ProviderRegistry()


def register_provider(cls: type[ModelProvider]) -> type[ModelProvider]:
    """Class decorator that instantiates and registers a ModelProvider explicitly on import."""
    registry.register(cls())
    return cls


def build_llm_fn(
    settings: Settings,
    *,
    known_names: list[str] | None = None,
    today: str | None = None,
    provider_registry: ProviderRegistry | None = None,
    http_client: httpx.AsyncClient | None = None,
) -> AsyncLLMFn | None:
    """Resolve the configured provider into an async extraction LLMFn, or None for deterministic rules."""
    reg = provider_registry or registry
    provider = reg.resolve(settings)
    if provider.name == "rules":
        return None

    async def _invoke(redacted_transcript: str, employee_name: str) -> str:
        result = await provider.extract_json(
            redacted_transcript,
            employee_name,
            settings,
            known_names=known_names,
            today=today,
            http_client=http_client,
        )
        if result is None:
            raise ProviderError(f"{provider.name} deferred to rules")
        return result

    return _invoke
