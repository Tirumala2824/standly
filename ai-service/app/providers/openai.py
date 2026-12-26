"""OpenAI-compatible chat completions provider using httpx."""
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

DEFAULT_OPENAI_BASE_URL = "https://api.openai.com/v1"


@register_provider
class OpenAIProvider:
    """Adapter for OpenAI and OpenAI-compatible chat completion endpoints."""

    @property
    def name(self) -> str:
        return "openai"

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
        if not settings.llm_api_key and not settings.llm_base_url:
            raise ProviderError("openai api key is not configured")

        base_url = (settings.llm_base_url or DEFAULT_OPENAI_BASE_URL).rstrip("/")
        url = f"{base_url}/chat/completions"
        headers: dict[str, str] = {"Content-Type": "application/json"}
        if settings.llm_api_key:
            headers["Authorization"] = f"Bearer {settings.llm_api_key}"

        payload = {
            "model": settings.llm_model,
            "temperature": 0,
            "response_format": {"type": "json_object"},
            "messages": [
                {"role": "system", "content": build_system_prompt()},
                {
                    "role": "user",
                    "content": build_user_prompt(
                        transcript,
                        employee_name,
                        known_names=known_names,
                        today=today,
                    ),
                },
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
            raise ProviderError("openai request timed out") from exc
        except httpx.HTTPStatusError as exc:
            raise ProviderError(f"openai returned HTTP {exc.response.status_code}") from exc
        except httpx.HTTPError as exc:
            raise ProviderError(f"openai transport error: {type(exc).__name__}") from exc
        except ValueError as exc:
            raise ProviderError("openai returned invalid json envelope") from exc

        try:
            content = data["choices"][0]["message"]["content"]
        except (KeyError, IndexError, TypeError) as exc:
            raise ProviderError("openai returned unexpected response structure") from exc

        if not isinstance(content, str) or not content.strip():
            raise ProviderError("openai returned empty content")
        return strip_json_fences(content)
