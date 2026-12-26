"""Environment-driven settings for the Standly Python AI & Skills microservice."""
from __future__ import annotations

import os
import secrets
from dataclasses import dataclass, field

MODES = ("local", "demo", "production")
_DEV_INTERNAL_TOKEN = "standly-dev-internal-token"


def _mode() -> str:
    mode = (os.getenv("STANDLY_MODE") or "local").strip().lower()
    return mode if mode in MODES else "local"


def _skill_timeout_seconds() -> float:
    raw = os.getenv("STANDLY_SKILL_TIMEOUT_SECONDS")
    if not raw:
        return 10.0
    try:
        val = float(raw)
        return val if val > 0 else 10.0
    except ValueError:
        return 10.0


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
    skill_timeout_seconds: float = field(default_factory=_skill_timeout_seconds)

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
