import asyncio
import logging
import sqlite3
import time
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager, suppress

from fastapi import FastAPI, Request, Response
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import JSONResponse
from starlette.datastructures import Headers, MutableHeaders
from starlette.types import ASGIApp, Message, Receive, Scope, Send

from . import config
from .db import connect, init_db
from .logging_utils import configure_logging, request_id_var, sanitize_request_id
from .routes import auth, calls, data, demo, employees, me, rbac, voice, webhooks
from .services import bolna_client, privacy, reports
from .services.rbac import (
    check_production_secrets,
    cleanup_expired_login_attempts,
    cleanup_expired_sessions,
    seed_rbac_defaults,
    validate_production_cors,
)


def _configure_logging() -> None:
    """Structured single-line JSON logs. Services log ids and statuses only, never transcript text (rule 8)."""
    configure_logging()


class RequestLoggingMiddleware:
    """Propagates X-Request-ID via contextvars and emits structured HTTP access logs."""

    def __init__(self, app: ASGIApp) -> None:
        self.app = app
        self._log = logging.getLogger("standly.http")

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return

        req_headers = Headers(scope=scope)
        req_id = sanitize_request_id(req_headers.get("x-request-id"))
        token = request_id_var.set(req_id)
        start = time.perf_counter()
        status_code = 500
        method = scope.get("method", "")
        path = scope.get("path", "")

        async def send_wrapper(message: Message) -> None:
            nonlocal status_code
            if message["type"] == "http.response.start":
                status_code = int(message["status"])
                headers = MutableHeaders(scope=message)
                headers["X-Request-ID"] = req_id
            await send(message)

        try:
            await self.app(scope, receive, send_wrapper)
        finally:
            duration_ms = round((time.perf_counter() - start) * 1000, 2)
            self._log.info(
                "%s %s %d %.2fms",
                method,
                path,
                status_code,
                duration_ms,
                extra={
                    "method": method,
                    "path": path,
                    "status_code": status_code,
                    "duration_ms": duration_ms,
                },
            )
            request_id_var.reset(token)


def _run_transcript_purge() -> int:
    conn = connect(config.settings.db_path)
    try:
        return privacy.purge_transcripts(
            conn,
            config.today_ist(),
            config.settings.transcript_retention_days,
        )
    finally:
        conn.close()


async def _transcript_purge_loop(interval_seconds: float) -> None:
    log = logging.getLogger("standly.privacy")
    while True:
        await asyncio.sleep(interval_seconds)
        try:
            await asyncio.to_thread(_run_transcript_purge)
        except asyncio.CancelledError:
            raise
        except Exception:  # noqa: BLE001 - transient DB errors must not terminate the retention loop
            log.exception("periodic transcript purge failed")


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    check_production_secrets()
    if config.settings.transcript_retention_days < 1:
        raise ValueError(
            f"STANDLY_TRANSCRIPT_RETENTION_DAYS must be >= 1, got {config.settings.transcript_retention_days}"
        )
    conn = connect(config.settings.db_path)
    try:
        init_db(conn)
        seed_rbac_defaults(conn)
        cleanup_expired_sessions(conn)
        cleanup_expired_login_attempts(conn)
        privacy.purge_transcripts(conn, config.today_ist(), config.settings.transcript_retention_days)
        reports.sync_insights(conn, config.today_ist())
        conn.commit()
    finally:
        conn.close()
    bolna_client.init_http_client()
    purge_task: asyncio.Task[None] | None = None
    interval = config.settings.transcript_purge_interval_seconds
    if interval > 0:
        purge_task = asyncio.create_task(_transcript_purge_loop(interval))
    logging.getLogger("standly").info(
        "started mode=%s bolna_live=%s clock=%s", config.settings.mode, config.settings.bolna_live,
        config.now_ist().isoformat(),
    )
    try:
        yield
    finally:
        if purge_task is not None:
            purge_task.cancel()
            with suppress(asyncio.CancelledError):
                await purge_task
        bolna_client.close_http_client()


def create_app() -> FastAPI:
    _configure_logging()
    if config.settings.is_production:
        validate_production_cors(config.settings.cors_origins)
    app = FastAPI(title="Standly API", version="3.0.0", lifespan=lifespan)
    app.add_middleware(
        CORSMiddleware,
        allow_origins=list(config.settings.cors_origins),
        allow_credentials=True,
        allow_methods=["GET", "POST", "PATCH", "DELETE", "OPTIONS"],
        allow_headers=["Content-Type", "Accept"],
        expose_headers=["X-Request-ID"],
    )

    @app.middleware("http")
    async def add_security_headers(request: Request, call_next) -> Response:
        response = await call_next(request)
        response.headers["X-Content-Type-Options"] = "nosniff"
        response.headers["X-Frame-Options"] = "DENY"
        response.headers["Referrer-Policy"] = "no-referrer"
        response.headers["Cache-Control"] = "no-store"
        return response

    app.add_middleware(RequestLoggingMiddleware)
    for router in (
        auth.router,
        rbac.router,
        voice.router,
        employees.router,
        calls.router,
        webhooks.router,
        data.router,
        me.router,
        demo.router,
    ):
        app.include_router(router)

    @app.get("/api/health", tags=["meta"])
    def health() -> dict:
        return {"status": "ok", "mode": config.settings.mode}

    @app.get("/api/ready", tags=["meta"])
    def ready() -> JSONResponse:
        conn = None
        try:
            conn = connect(config.settings.db_path)
            conn.execute("SELECT 1").fetchone()
        except Exception as exc:  # noqa: BLE001 - report any DB/IO failure as unready
            logging.getLogger("standly.ready").warning(
                "readiness check failed: %s", type(exc).__name__
            )
            return JSONResponse(
                status_code=503,
                content={"status": "unavailable", "database": "error"},
            )
        finally:
            if conn is not None:
                conn.close()
        return JSONResponse(
            status_code=200,
            content={"status": "ok", "database": "ok"},
        )

    logger = logging.getLogger("standly")

    @app.exception_handler(sqlite3.IntegrityError)
    async def _integrity_error(request: Request, exc: sqlite3.IntegrityError) -> JSONResponse:
        logger.warning("db_integrity_error method=%s path=%s error=%s", request.method, request.url.path, type(exc).__name__)
        return JSONResponse(status_code=409, content={"detail": "conflict with existing data"})

    @app.exception_handler(sqlite3.OperationalError)
    async def _operational_error(request: Request, exc: sqlite3.OperationalError) -> JSONResponse:
        logger.error("db_operational_error method=%s path=%s error=%s", request.method, request.url.path, type(exc).__name__)
        return JSONResponse(status_code=503, content={"detail": "database temporarily unavailable"})

    @app.exception_handler(Exception)
    async def _unhandled_error(request: Request, exc: Exception) -> JSONResponse:
        logger.error("unhandled_error method=%s path=%s error=%s", request.method, request.url.path, type(exc).__name__)
        return JSONResponse(status_code=500, content={"detail": "internal server error"})

    return app


app = create_app()
