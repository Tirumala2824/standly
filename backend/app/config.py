"""Environment-driven settings. Secrets come only from env vars or backend/.env (git-ignored).

Run modes (STANDLY_MODE):
  * local (default)  real clock; Bolna is live only if BOLNA_API_KEY is set; demo endpoints off.
  * demo             deterministic demo: optional pinned clock (STANDLY_DEMO_NOW), Bolna is never
                     contacted (every call is a labelled simulation), demo reset/simulate endpoints on,
                     demo accounts listed on the sign-in screen.
  * production       requires STANDLY_SESSION_SECRET and BOLNA_WEBHOOK_SECRET; never seeds the
                     well-known demo accounts and never lists accounts publicly.
"""
from __future__ import annotations

import os
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

BASE_DIR = Path(__file__).resolve().parents[1]  # .../backend
REPO_DIR = BASE_DIR.parent  # repo root (holds seeds/, frontend/)
TIMEZONE = "Asia/Kolkata"
MODES = ("local", "demo", "production")


def _tz(name: str):
    try:
        return ZoneInfo(name)
    except ZoneInfoNotFoundError:
        return timezone(timedelta(hours=5, minutes=30)) if name == TIMEZONE else timezone.utc


def _ist_tz():
    return _tz(TIMEZONE)


IST_TZ = _ist_tz()


def _load_dotenv(path: Path) -> None:
    if not path.exists() or os.getenv("STANDLY_SKIP_DOTENV") == "1":
        return
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, value = line.split("=", 1)
        os.environ.setdefault(key.strip(), value.strip().strip("'\""))


_load_dotenv(BASE_DIR / ".env")


def _env_path(name: str, default: Path) -> Path:
    value = os.getenv(name)
    if not value:
        return default
    p = Path(value)
    return p if p.is_absolute() else REPO_DIR / p


class InsecureConfiguration(RuntimeError):
    """Raised when configuration is invalid or insecure for the requested mode."""


def _mode() -> str:
    raw = os.getenv("STANDLY_MODE")
    if raw is None or not raw.strip():
        return "local"
    mode = raw.strip().lower()
    if mode not in MODES:
        raise InsecureConfiguration(
            f"Invalid STANDLY_MODE={raw!r}; expected one of {', '.join(MODES)}"
        )
    return mode


def _demo_now() -> datetime | None:
    raw = (os.getenv("STANDLY_DEMO_NOW") or "").strip()
    if not raw:
        return None
    parsed = datetime.fromisoformat(raw)
    return parsed if parsed.tzinfo else parsed.replace(tzinfo=IST_TZ)


def _env_int(name: str, default: int) -> int:
    raw = os.getenv(name)
    if raw is None or not raw.strip():
        return default
    return int(raw.strip())


def _env_float(name: str, default: float) -> float:
    raw = os.getenv(name)
    if raw is None or not raw.strip():
        return default
    return float(raw.strip())


@dataclass(frozen=True)
class Settings:
    db_path: Path = field(default_factory=lambda: _env_path("STANDLY_DB_PATH", BASE_DIR / "data" / "standly.db"))
    mode: str = field(default_factory=_mode)
    # Pinned "now" for the demo (only honoured in demo mode), e.g. 2026-12-18T10:30:00+05:30.
    demo_now: datetime | None = field(default_factory=_demo_now)
    bolna_api_key: str | None = field(default_factory=lambda: os.getenv("BOLNA_API_KEY") or None)
    bolna_base_url: str = field(default_factory=lambda: os.getenv("BOLNA_BASE_URL", "https://api.bolna.ai"))
    bolna_agent_id: str | None = field(default_factory=lambda: os.getenv("BOLNA_AGENT_ID") or None)
    bolna_from_number: str | None = field(default_factory=lambda: os.getenv("BOLNA_FROM_NUMBER") or None)
    bolna_webhook_secret: str | None = field(default_factory=lambda: os.getenv("BOLNA_WEBHOOK_SECRET") or None)
    # Bolna's published webhook source IPs go here (comma-separated). Empty = no IP check.
    bolna_webhook_allowed_ips: tuple[str, ...] = field(
        default_factory=lambda: tuple(i.strip() for i in os.getenv("BOLNA_WEBHOOK_ALLOWED_IPS", "").split(",") if i.strip())
    )
    webhook_max_body_bytes: int = field(
        default_factory=lambda: int(os.getenv("STANDLY_WEBHOOK_MAX_BODY_BYTES", str(256 * 1024)) or (256 * 1024))
    )
    bolna_connect_timeout: float = field(
        default_factory=lambda: float(os.getenv("BOLNA_CONNECT_TIMEOUT", "5.0") or 5.0)
    )
    bolna_read_timeout: float = field(
        default_factory=lambda: float(os.getenv("BOLNA_READ_TIMEOUT", "15.0") or 15.0)
    )
    bolna_fetch_max_retries: int = field(
        default_factory=lambda: int(os.getenv("BOLNA_FETCH_MAX_RETRIES", "2") or 2)
    )
    bolna_fetch_backoff_seconds: float = field(
        default_factory=lambda: float(os.getenv("BOLNA_FETCH_BACKOFF_SECONDS", "0.25") or 0.25)
    )
    bolna_sync_batch_limit: int = field(
        default_factory=lambda: int(os.getenv("BOLNA_SYNC_BATCH_LIMIT", "25") or 25)
    )
    bolna_detail_sync_timeout: float = field(
        default_factory=lambda: float(os.getenv("BOLNA_DETAIL_SYNC_TIMEOUT", "3.0") or 3.0)
    )
    # Number of trusted reverse proxies in front of the API (e.g. 1 behind Catalyst API Gateway). 0 = direct.
    proxy_hops: int = field(default_factory=lambda: int(os.getenv("STANDLY_PROXY_HOPS", "0") or 0))
    # Bolna post-call extraction category whose extraction names match ExtractedUpdate fields.
    bolna_extraction_category: str = field(default_factory=lambda: os.getenv("BOLNA_EXTRACTION_CATEGORY", "standup"))
    calling_window: str = field(default_factory=lambda: os.getenv("CALLING_WINDOW", "10:00-18:00"))
    session_secret: str | None = field(default_factory=lambda: os.getenv("STANDLY_SESSION_SECRET") or None)
    # Raw transcripts are deleted after this many days; structured updates are kept (rule 8).
    transcript_retention_days: int = field(
        default_factory=lambda: _env_int("STANDLY_TRANSCRIPT_RETENTION_DAYS", 30)
    )
    # Interval (seconds) for periodic raw transcript purging in lifespan; 0 disables periodic runs.
    transcript_purge_interval_seconds: float = field(
        default_factory=lambda: _env_float("STANDLY_TRANSCRIPT_PURGE_INTERVAL_SECONDS", 3600.0)
    )
    cors_origins: tuple[str, ...] = field(
        default_factory=lambda: tuple(o.strip() for o in os.getenv("CORS_ORIGINS", "http://localhost:3000").split(",") if o.strip())
    )

    def __post_init__(self) -> None:
        if self.mode not in MODES:
            raise InsecureConfiguration(
                f"Invalid STANDLY_MODE={self.mode!r}; expected one of {', '.join(MODES)}"
            )
        if self.transcript_retention_days < 1:
            raise ValueError(
                f"STANDLY_TRANSCRIPT_RETENTION_DAYS must be >= 1, got {self.transcript_retention_days}"
            )
        if self.transcript_purge_interval_seconds < 0:
            raise ValueError(
                "STANDLY_TRANSCRIPT_PURGE_INTERVAL_SECONDS must be >= 0, "
                f"got {self.transcript_purge_interval_seconds}"
            )

    @property
    def is_demo(self) -> bool:
        return self.mode == "demo"

    @property
    def is_production(self) -> bool:
        return self.mode == "production"

    @property
    def bolna_live(self) -> bool:
        """True only when a real Bolna call could be placed. Demo mode never contacts Bolna."""
        return bool(self.bolna_api_key) and not self.is_demo


settings = Settings()


def now_ist() -> datetime:
    """App clock. In demo mode with STANDLY_DEMO_NOW set, time is pinned so the demo is reproducible."""
    if settings.is_demo and settings.demo_now is not None:
        return settings.demo_now.astimezone(IST_TZ)
    return datetime.now(IST_TZ)


def today_ist() -> str:
    return now_ist().date().isoformat()
