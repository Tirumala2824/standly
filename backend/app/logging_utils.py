"""Stdlib JSON structured logging and per-request correlation helpers."""
from __future__ import annotations

import contextvars
import json
import logging
import uuid
from datetime import datetime, timezone

request_id_var: contextvars.ContextVar[str | None] = contextvars.ContextVar("request_id", default=None)

_HTTP_EXTRA_FIELDS = ("method", "path", "status_code", "duration_ms")
_MAX_REQUEST_ID_LEN = 128


def sanitize_request_id(raw: str | None) -> str:
    """Return a safe request ID from an incoming header, or generate a UUID4."""
    if raw is not None:
        candidate = raw.strip()
        if (
            candidate
            and len(candidate) <= _MAX_REQUEST_ID_LEN
            and not any(ord(ch) < 32 or ord(ch) == 127 for ch in candidate)
        ):
            return candidate
    return str(uuid.uuid4())


class JsonFormatter(logging.Formatter):
    """Formats every log record as a single-line JSON object with safe escaping."""

    def format(self, record: logging.LogRecord) -> str:
        payload: dict[str, object] = {
            "ts": datetime.fromtimestamp(record.created, tz=timezone.utc).isoformat(),
            "level": record.levelname,
            "logger": record.name,
            "request_id": getattr(record, "request_id", None) or request_id_var.get(),
            "msg": record.getMessage(),
        }
        for key in _HTTP_EXTRA_FIELDS:
            value = getattr(record, key, None)
            if value is not None:
                payload[key] = value
        if record.exc_info:
            payload["exc_info"] = self.formatException(record.exc_info)
        if record.stack_info:
            payload["stack_info"] = self.formatStack(record.stack_info)
        return json.dumps(payload, separators=(",", ":"), ensure_ascii=True)


def configure_logging(level: int = logging.INFO) -> None:
    """Configure root logging with single-line JSON output without duplicating handlers."""
    root = logging.getLogger()
    root.setLevel(level)
    formatter = JsonFormatter()

    stream_handlers = [h for h in root.handlers if type(h) is logging.StreamHandler]
    if stream_handlers:
        for handler in stream_handlers:
            handler.setFormatter(formatter)
    else:
        handler = logging.StreamHandler()
        handler.setFormatter(formatter)
        root.addHandler(handler)
