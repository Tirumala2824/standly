"""Internal service-to-service authentication for the Python AI microservice."""
from __future__ import annotations

import hmac
import os

from fastapi import Header, HTTPException

from .config import _DEV_INTERNAL_TOKEN

INTERNAL_TOKEN_HEADER = "X-Standly-Internal-Token"


def expected_internal_token() -> str:
    return os.getenv("STANDLY_INTERNAL_TOKEN") or _DEV_INTERNAL_TOKEN


def require_internal_token(
    x_standly_internal_token: str | None = Header(default=None, alias=INTERNAL_TOKEN_HEADER),
) -> str:
    expected = expected_internal_token()
    if not x_standly_internal_token or not hmac.compare_digest(
        x_standly_internal_token.encode("utf-8"), expected.encode("utf-8")
    ):
        raise HTTPException(status_code=401, detail="Invalid or missing internal service token")
    return x_standly_internal_token
