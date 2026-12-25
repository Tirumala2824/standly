import logging
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI
from fastapi.middleware.cors import CORSMiddleware

from . import config
from .db import connect, init_db
from .routes import auth, calls, data, demo, employees, me, rbac, voice, webhooks
from .services import bolna_client, privacy
from .services.rbac import check_production_secrets, seed_rbac_defaults


def _configure_logging() -> None:
    """Structured key=value logs. Services log ids and statuses only, never transcript text (rule 8)."""
    logging.basicConfig(
        level=logging.INFO,
        format="ts=%(asctime)s level=%(levelname)s logger=%(name)s msg=%(message)s",
    )


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    check_production_secrets()
    conn = connect(config.settings.db_path)
    init_db(conn)
    seed_rbac_defaults(conn)
    privacy.purge_transcripts(conn, config.today_ist(), config.settings.transcript_retention_days)
    conn.close()
    bolna_client.init_http_client()
    logging.getLogger("standly").info(
        "started mode=%s bolna_live=%s clock=%s", config.settings.mode, config.settings.bolna_live,
        config.now_ist().isoformat(),
    )
    try:
        yield
    finally:
        bolna_client.close_http_client()


def create_app() -> FastAPI:
    _configure_logging()
    app = FastAPI(title="Standly API", version="3.0.0", lifespan=lifespan)
    app.add_middleware(
        CORSMiddleware,
        allow_origins=list(config.settings.cors_origins),
        allow_credentials=True,
        allow_methods=["*"],
        allow_headers=["*"],
    )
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

    return app


app = create_app()
