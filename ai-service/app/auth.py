"""Internal service-to-service authentication and signed actor-context verification."""
from __future__ import annotations

import base64
import hashlib
import hmac
import json
import os
import time
from typing import Any

from fastapi import Header, HTTPException
from pydantic import BaseModel, Field

from .config import _DEV_INTERNAL_TOKEN, load_settings

INTERNAL_TOKEN_HEADER = "X-Standly-Internal-Token"
ACTOR_HEADER = "X-Standly-Actor"
ACTOR_SIGNATURE_HEADER = "X-Standly-Actor-Signature"
ACTOR_SIGNING_PREFIX = b"standly-actor-v1:"
MAX_CLOCK_SKEW_SECONDS = 60


class ActorContext(BaseModel):
    account_id: str
    role_id: str
    team: str = ""
    permissions: list[str] = Field(default_factory=list)
    iat: int
    exp: int


def expected_internal_token() -> str:
    return os.getenv("STANDLY_INTERNAL_TOKEN") or _DEV_INTERNAL_TOKEN


def compute_actor_signature(encoded_actor: str, token: str | None = None) -> str:
    secret = (token if token is not None else expected_internal_token()).encode("utf-8")
    digest = hmac.new(secret, ACTOR_SIGNING_PREFIX + encoded_actor.encode("utf-8"), hashlib.sha256).hexdigest()
    return f"sha256={digest}"


def sign_actor_context(actor: ActorContext | dict[str, Any], token: str | None = None) -> tuple[str, str]:
    payload = actor.model_dump() if isinstance(actor, ActorContext) else actor
    raw_json = json.dumps(payload, separators=(",", ":")).encode("utf-8")
    encoded = base64.b64encode(raw_json).decode("ascii")
    sig = compute_actor_signature(encoded, token=token)
    return encoded, sig


def require_internal_token(
    x_standly_internal_token: str | None = Header(default=None, alias=INTERNAL_TOKEN_HEADER),
) -> str:
    expected = expected_internal_token()
    if not x_standly_internal_token or not hmac.compare_digest(
        x_standly_internal_token.encode("utf-8"), expected.encode("utf-8")
    ):
        raise HTTPException(status_code=401, detail="Invalid or missing internal service token")
    return x_standly_internal_token


def verify_actor_context(
    x_standly_actor: str | None = Header(default=None, alias=ACTOR_HEADER),
    x_standly_actor_signature: str | None = Header(default=None, alias=ACTOR_SIGNATURE_HEADER),
) -> ActorContext | None:
    """Verify HMAC-SHA256 signed actor context header.

    In production mode, unsigned or missing actor headers are rejected with HTTP 401.
    In local/demo mode, missing headers are tolerated only when both headers are absent;
    partial, tampered, malformed, or expired headers are always rejected with HTTP 401.
    """
    settings = load_settings()

    if not x_standly_actor and not x_standly_actor_signature:
        if settings.is_production:
            raise HTTPException(status_code=401, detail="Missing signed actor context headers")
        return None

    if not x_standly_actor or not x_standly_actor_signature:
        raise HTTPException(status_code=401, detail="Incomplete signed actor context headers")

    if not x_standly_actor_signature.startswith("sha256="):
        raise HTTPException(status_code=401, detail="Invalid actor context signature format")

    expected_sig = compute_actor_signature(x_standly_actor)
    if not hmac.compare_digest(
        x_standly_actor_signature.encode("utf-8"),
        expected_sig.encode("utf-8"),
    ):
        raise HTTPException(status_code=401, detail="Invalid actor context signature")

    try:
        decoded_bytes = base64.b64decode(x_standly_actor.encode("ascii"), validate=True)
        parsed = json.loads(decoded_bytes.decode("utf-8"))
        actor = ActorContext.model_validate(parsed)
    except Exception as exc:
        raise HTTPException(status_code=401, detail="Malformed actor context payload") from exc

    now = int(time.time())
    if actor.exp < now:
        raise HTTPException(status_code=401, detail="Actor context has expired")
    if actor.iat > now + MAX_CLOCK_SKEW_SECONDS:
        raise HTTPException(status_code=401, detail="Actor context issued-at timestamp is invalid")

    return actor
