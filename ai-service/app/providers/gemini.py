"""Google Gemini generateContent provider using httpx."""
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

DEFAULT_GEMINI_BASE_URL = "https://generativelanguage.googleapis.com/v1beta"


@register_provider
class GeminiProvider:
    """Adapter for the Google Gemini generateContent REST API."""

    @property
    def name(self) -> str:
        return "gemini"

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
            raise ProviderError("gemini api key is not configured")

        base_url = (settings.llm_base_url or DEFAULT_GEMINI_BASE_URL).rstrip("/")
        url = f"{base_url}/models/{settings.llm_model}:generateContent"
        headers = {
            "Content-Type": "application/json",
            "x-goog-api-key": settings.llm_api_key,
        }
        payload = {
            "system_instruction": {"parts": [{"text": build_system_prompt()}]},
            "contents": [
                {
                    "role": "user",
                    "parts": [
                        {
                            "text": build_user_prompt(
                                transcript,
                                employee_name,
                                known_names=known_names,
                                today=today,
                            )
                        }
                    ],
                }
            ],
            "generationConfig": {
                "temperature": 0,
                "responseMimeType": "application/json",
            },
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
            raise ProviderError("gemini request timed out") from exc
        except httpx.HTTPStatusError as exc:
            raise ProviderError(f"gemini returned HTTP {exc.response.status_code}") from exc
        except httpx.HTTPError as exc:
            raise ProviderError(f"gemini transport error: {type(exc).__name__}") from exc
        except ValueError as exc:
            raise ProviderError("gemini returned invalid json envelope") from exc

        try:
            text = data["candidates"][0]["content"]["parts"][0]["text"]
        except (KeyError, IndexError, TypeError) as exc:
            raise ProviderError("gemini returned unexpected response structure") from exc

        if not isinstance(text, str) or not text.strip():
            raise ProviderError("gemini returned empty content")
        return strip_json_fences(text)
