import sqlite3

from fastapi import APIRouter, Depends, HTTPException, Request

from .. import config
from ..db import get_conn
from ..services.webhooks import WebhookError, ingest_event

router = APIRouter(prefix="/api/webhooks", tags=["webhooks"])


@router.post("/bolna")
async def bolna_webhook(request: Request, conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    body = await request.body()
    signature = request.headers.get("x-standly-signature") or request.headers.get("x-bolna-signature")
    try:
        result = ingest_event(conn, body, signature, config.settings.bolna_webhook_secret)
    except WebhookError as exc:
        raise HTTPException(401, str(exc)) from exc
    return {"result": result}
