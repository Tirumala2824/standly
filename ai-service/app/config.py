"""Environment-driven settings for the Standly Python AI & Skills microservice."""
from __future__ import annotations

import os
import secrets
from dataclasses import dataclass, field

MODES = ("local", "demo", "production")
_DEV_INTERNAL_TOKEN = "standly-dev-internal-token"
_DEFAULT_LLM_PROVIDER = "auto"
_DEFAULT_LLM_MODEL = "gpt-4o-mini"
_DEFAULT_LLM_TIMEOUT_SECONDS = 15.0


def _mode() -> str:
    mode = (os.getenv("STANDLY_MODE") or "local").strip().lower()
    return mode if mode in MODES else "local"


def _llm_provider() -> str:
    return (os.getenv("LLM_PROVIDER") or _DEFAULT_LLM_PROVIDER).strip().lower() or _DEFAULT_LLM_PROVIDER


def _llm_model() -> str:
    return (
        (os.getenv("LLM_MODEL") or os.getenv("OPENAI_MODEL") or _DEFAULT_LLM_MODEL).strip()
        or _DEFAULT_LLM_MODEL
    )


def _llm_api_key(provider: str | None = None) -> str | None:
    explicit = (os.getenv("LLM_API_KEY") or "").strip()
    if explicit:
        return explicit
    prov = (provider or _llm_provider()).strip().lower()
    candidates: tuple[str, ...]
    if prov == "gemini":
        candidates = ("GEMINI_API_KEY",)
    elif prov == "anthropic":
        candidates = ("ANTHROPIC_API_KEY",)
    elif prov in ("openai", "auto"):
        candidates = ("OPENAI_API_KEY",)
    elif prov == "rules":
        candidates = ()
    else:
        candidates = ("OPENAI_API_KEY", "GEMINI_API_KEY", "ANTHROPIC_API_KEY")
    for env_name in candidates:
        value = (os.getenv(env_name) or "").strip()
        if value:
            return value
    return None


def _llm_base_url() -> str | None:
    raw = (os.getenv("LLM_BASE_URL") or "").strip()
    return raw.rstrip("/") if raw else None


def _llm_timeout_seconds() -> float:
    raw = (os.getenv("LLM_TIMEOUT_SECONDS") or "").strip()
    if not raw:
        return _DEFAULT_LLM_TIMEOUT_SECONDS
    try:
        value = float(raw)
        return value if value > 0 else _DEFAULT_LLM_TIMEOUT_SECONDS
    except ValueError:
        return _DEFAULT_LLM_TIMEOUT_SECONDS


def _skill_timeout_seconds() -> float:
    raw = os.getenv("STANDLY_SKILL_TIMEOUT_SECONDS")
    if not raw:
        return 10.0
    try:
        val = float(raw)
        return val if val > 0 else 10.0
    except ValueError:
        return 10.0


_DEFAULT_MAX_REQUEST_BODY_BYTES = 2 * 1024 * 1024  # 2 MiB


def _max_request_body_bytes() -> int:
    raw = (os.getenv("STANDLY_AI_MAX_BODY_BYTES") or "").strip()
    if not raw:
        return _DEFAULT_MAX_REQUEST_BODY_BYTES
    try:
        val = int(raw)
        return val if val > 0 else _DEFAULT_MAX_REQUEST_BODY_BYTES
    except ValueError:
        return _DEFAULT_MAX_REQUEST_BODY_BYTES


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
    llm_provider: str = field(default_factory=_llm_provider)
    llm_model: str = field(default_factory=_llm_model)
    llm_api_key: str | None = field(default_factory=_llm_api_key, repr=False)
    llm_base_url: str | None = field(default_factory=_llm_base_url)
    llm_timeout_seconds: float = field(default_factory=_llm_timeout_seconds)
    skill_timeout_seconds: float = field(default_factory=_skill_timeout_seconds)
    max_request_body_bytes: int = field(default_factory=_max_request_body_bytes)

    @property
    def is_production(self) -> bool:
        return self.mode == "production"

    @property
    def is_demo(self) -> bool:
        return self.mode == "demo"

    @property
    def resolved_llm_provider(self) -> str:
        """Resolve the active provider name honoring demo mode and auto fallback."""
        if self.is_demo:
            return "rules"
        provider = (self.llm_provider or _DEFAULT_LLM_PROVIDER).strip().lower()
        if provider == "rules":
            return "rules"
        if provider == "auto":
            return "openai" if self.llm_api_key else "rules"
        return provider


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
