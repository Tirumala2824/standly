from fastapi import APIRouter, HTTPException, Request
from starlette.concurrency import run_in_threadpool

from .. import config
from ..db import connect
from ..services import bolna_client
from ..services.webhooks import (
    SECRET_HEADER,
    SIGNATURE_HEADERS,
    WebhookError,
    WebhookPayloadError,
    WebhookRetry,
    client_ip,
    ingest_event,
)

router = APIRouter(prefix="/api/webhooks", tags=["webhooks"])


async def _read_bounded_body(request: Request, max_bytes: int) -> bytes:
    content_length = request.headers.get("content-length")
    if content_length is not None:
        try:
            if int(content_length) > max_bytes:
                raise HTTPException(413, "webhook payload too large")
        except ValueError:
            pass
    buf = bytearray()
    async for chunk in request.stream():
        if len(buf) + len(chunk) > max_bytes:
            raise HTTPException(413, "webhook payload too large")
        buf.extend(chunk)
    return bytes(buf)


def _ingest_in_worker(
    settings: config.Settings,
    body: bytes,
    signature: str | None,
    secret_header: str | None,
    caller_ip: str | None,
) -> str:
    conn = connect(settings.db_path)
    try:
        return ingest_event(
            conn,
            body,
            signature,
            settings.bolna_webhook_secret,
            secret_header=secret_header,
            client_ip=caller_ip,
            allowed_ips=settings.bolna_webhook_allowed_ips,
            # With a key configured, never trust a claimed completion as sent: re-fetch it from Bolna.
            fetch=bolna_client.fetch_execution if settings.bolna_live else None,
        )
    finally:
        conn.close()


@router.post("/bolna")
async def bolna_webhook(request: Request) -> dict:
    settings = config.settings
    body = await _read_bounded_body(request, settings.webhook_max_body_bytes)
    signature = next((request.headers[h] for h in SIGNATURE_HEADERS if h in request.headers), None)
    caller_ip = client_ip(
        request.headers.get("x-forwarded-for"),
        request.client.host if request.client else None,
        settings.proxy_hops,
    )
    try:
        result = await run_in_threadpool(
            _ingest_in_worker,
            settings,
            body,
            signature,
            request.headers.get(SECRET_HEADER),
            caller_ip,
        )
    except WebhookPayloadError as exc:
        raise HTTPException(400, str(exc)) from exc
    except WebhookError as exc:
        raise HTTPException(401, str(exc)) from exc
    except WebhookRetry as exc:
        raise HTTPException(503, "unable to verify webhook with voice provider; please retry") from exc
    return {"result": result}
