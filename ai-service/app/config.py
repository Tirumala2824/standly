"""Environment-driven settings for the Standly Python AI & Skills microservice."""
from __future__ import annotations

import os
import secrets
from dataclasses import dataclass, field

MODES = ("local", "demo", "production")
_DEV_INTERNAL_TOKEN = "standly-dev-internal-token"
DEFAULT_MCP_STDIO_ALLOWLIST = ("npx", "uvx", "node", "python3")


def _mode() -> str:
    mode = (os.getenv("STANDLY_MODE") or "local").strip().lower()
    return mode if mode in MODES else "local"


def _mcp_stdio_allowlist() -> tuple[str, ...]:
    raw = os.getenv("STANDLY_MCP_STDIO_ALLOWLIST")
    if raw is None:
        return DEFAULT_MCP_STDIO_ALLOWLIST
    items = tuple(item.strip() for item in raw.split(",") if item.strip())
    return items


def _mcp_default_timeout() -> float:
    raw = os.getenv("STANDLY_MCP_DEFAULT_TIMEOUT_SECONDS", "30")
    try:
        val = float(raw)
        return max(1.0, min(val, 300.0))
    except ValueError:
        return 30.0


class InsecureConfiguration(RuntimeError):
    """Raised at startup when production mode lacks required internal credentials."""


@dataclass(frozen=True)
class Settings:
    mode: str = field(default_factory=_mode)
    internal_token: str = field(
        default_factory=lambda: os.getenv("STANDLY_INTERNAL_TOKEN") or _DEV_INTERNAL_TOKEN
    )
    bolna_extraction_category: str = field(
        default_factory=lambda: os.getenv("BOLNA_EXTRACTION_CATEGORY", "standup")
    )
    log_level: str = field(default_factory=lambda: os.getenv("LOG_LEVEL", "INFO").upper())
    mcp_stdio_allowlist: tuple[str, ...] = field(default_factory=_mcp_stdio_allowlist)
    mcp_default_timeout_seconds: float = field(default_factory=_mcp_default_timeout)

    @property
    def is_production(self) -> bool:
        return self.mode == "production"


def load_settings() -> Settings:
    return Settings()


def validate_production_config(cfg: Settings | None = None) -> None:
    s = cfg or load_settings()
    if not s.is_production:
        return
    token = os.getenv("STANDLY_INTERNAL_TOKEN") or ""
    if len(token) < 16 or token == _DEV_INTERNAL_TOKEN:
        raise InsecureConfiguration(
            "production mode requires STANDLY_INTERNAL_TOKEN (>= 16 chars, non-default)"
        )


def generate_ephemeral_token() -> str:
    return secrets.token_hex(24)
