import sqlite3

from fastapi import APIRouter, Depends, HTTPException, Request

from .. import config
from ..db import get_conn
from ..services import bolna_client
from ..services.webhooks import (
    SECRET_HEADER,
    SIGNATURE_HEADERS,
    WebhookError,
    WebhookRetry,
    client_ip,
    ingest_event,
)

router = APIRouter(prefix="/api/webhooks", tags=["webhooks"])


@router.post("/bolna")
async def bolna_webhook(request: Request, conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    body = await request.body()
    settings = config.settings
    signature = next((request.headers[h] for h in SIGNATURE_HEADERS if h in request.headers), None)
    try:
        result = ingest_event(
            conn,
            body,
            signature,
            settings.bolna_webhook_secret,
            secret_header=request.headers.get(SECRET_HEADER),
            client_ip=client_ip(
                request.headers.get("x-forwarded-for"),
                request.client.host if request.client else None,
                settings.proxy_hops,
            ),
            allowed_ips=settings.bolna_webhook_allowed_ips,
            # With a key configured, never trust a claimed completion as sent: re-fetch it from Bolna.
            fetch=bolna_client.fetch_execution if settings.bolna_api_key else None,
        )
    except WebhookError as exc:
        raise HTTPException(401, str(exc)) from exc
    except WebhookRetry as exc:
        raise HTTPException(503, str(exc)) from exc
    return {"result": result}
