"""Environment-driven settings. Secrets come only from env vars or backend/.env (git-ignored)."""
from __future__ import annotations

import os
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

BASE_DIR = Path(__file__).resolve().parents[1]  # .../backend
REPO_DIR = BASE_DIR.parent  # repo root (holds seeds/, frontend/)
TIMEZONE = "Asia/Kolkata"


def _ist_tz():
    try:
        return ZoneInfo(TIMEZONE)
    except ZoneInfoNotFoundError:
        return timezone(timedelta(hours=5, minutes=30))


IST_TZ = _ist_tz()


def _load_dotenv(path: Path) -> None:
    if not path.exists():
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


@dataclass(frozen=True)
class Settings:
    db_path: Path = field(default_factory=lambda: _env_path("STANDLY_DB_PATH", BASE_DIR / "data" / "standly.db"))
    bolna_api_key: str | None = field(default_factory=lambda: os.getenv("BOLNA_API_KEY") or None)
    bolna_base_url: str = field(default_factory=lambda: os.getenv("BOLNA_BASE_URL", "https://api.bolna.ai"))
    bolna_agent_id: str | None = field(default_factory=lambda: os.getenv("BOLNA_AGENT_ID") or None)
    bolna_from_number: str | None = field(default_factory=lambda: os.getenv("BOLNA_FROM_NUMBER") or None)
    bolna_webhook_secret: str | None = field(default_factory=lambda: os.getenv("BOLNA_WEBHOOK_SECRET") or None)
    # Bolna's published webhook source IPs go here (comma-separated). Empty = no IP check.
    bolna_webhook_allowed_ips: tuple[str, ...] = field(
        default_factory=lambda: tuple(i.strip() for i in os.getenv("BOLNA_WEBHOOK_ALLOWED_IPS", "").split(",") if i.strip())
    )
    # Number of trusted reverse proxies in front of the API (e.g. 1 behind Catalyst API Gateway). 0 = direct.
    proxy_hops: int = field(default_factory=lambda: int(os.getenv("STANDLY_PROXY_HOPS", "0") or 0))
    # Bolna post-call extraction category whose extraction names match ExtractedUpdate fields.
    bolna_extraction_category: str = field(default_factory=lambda: os.getenv("BOLNA_EXTRACTION_CATEGORY", "standup"))
    calling_window: str = field(default_factory=lambda: os.getenv("CALLING_WINDOW", "10:00-18:00"))
    cors_origins: tuple[str, ...] = field(
        default_factory=lambda: tuple(o.strip() for o in os.getenv("CORS_ORIGINS", "http://localhost:3000").split(",") if o.strip())
    )


settings = Settings()


def now_ist() -> datetime:
    return datetime.now(_ist_tz())


def today_ist() -> str:
    return now_ist().date().isoformat()
