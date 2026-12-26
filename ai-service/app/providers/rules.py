"""No-op deterministic rules provider (zero outbound HTTP requests)."""
from __future__ import annotations

from typing import TYPE_CHECKING

from ..config import Settings
from .base import register_provider

if TYPE_CHECKING:
    import httpx


@register_provider
class RulesProvider:
    """Explicit no-op provider that defers extraction to deterministic rules."""

    @property
    def name(self) -> str:
        return "rules"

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
        return None
