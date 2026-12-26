"""Anthropic Messages API provider using httpx."""
from __future__ import annotations

import httpx

from ..config import Settings
from .base import (
    ProviderError,
    build_system_prompt,
    build_user_prompt,
    register_provider,
    resolve_http_client,
    strip_json_fences,
)

DEFAULT_ANTHROPIC_BASE_URL = "https://api.anthropic.com/v1"
ANTHROPIC_API_VERSION = "2023-06-01"


@register_provider
class AnthropicProvider:
    """Adapter for the Anthropic Messages REST API."""

    @property
    def name(self) -> str:
        return "anthropic"

    async def extract_json(
        self,
        transcript: str,
        employee_name: str,
        settings: Settings,
        *,
        known_names: list[str] | None = None,
        today: str | None = None,
        http_client: httpx.AsyncClient | None = None,
    ) -> str:
        if not settings.llm_api_key:
            raise ProviderError("anthropic api key is not configured")

        base_url = (settings.llm_base_url or DEFAULT_ANTHROPIC_BASE_URL).rstrip("/")
        url = f"{base_url}/messages"
        headers = {
            "Content-Type": "application/json",
            "x-api-key": settings.llm_api_key,
            "anthropic-version": ANTHROPIC_API_VERSION,
        }
        payload = {
            "model": settings.llm_model,
            "max_tokens": 1024,
            "temperature": 0,
            "system": build_system_prompt(),
            "messages": [
                {
                    "role": "user",
                    "content": build_user_prompt(
                        transcript,
                        employee_name,
                        known_names=known_names,
                        today=today,
                    ),
                }
            ],
        }

        try:
            async with resolve_http_client(
                http_client, timeout=settings.llm_timeout_seconds
            ) as client:
                response = await client.post(
                    url,
                    headers=headers,
                    json=payload,
                    timeout=settings.llm_timeout_seconds,
                )
            response.raise_for_status()
            data = response.json()
        except httpx.TimeoutException as exc:
            raise ProviderError("anthropic request timed out") from exc
        except httpx.HTTPStatusError as exc:
            raise ProviderError(f"anthropic returned HTTP {exc.response.status_code}") from exc
        except httpx.HTTPError as exc:
            raise ProviderError(f"anthropic transport error: {type(exc).__name__}") from exc
        except ValueError as exc:
            raise ProviderError("anthropic returned invalid json envelope") from exc

        try:
            blocks = data["content"]
            text = next(
                (block["text"] for block in blocks if isinstance(block, dict) and block.get("type") == "text"),
                None,
            )
        except (KeyError, TypeError) as exc:
            raise ProviderError("anthropic returned unexpected response structure") from exc

        if not isinstance(text, str) or not text.strip():
            raise ProviderError("anthropic returned empty content")
        return strip_json_fences(text)
