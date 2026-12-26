"""FastAPI entrypoint for the Standly Python AI & Skills microservice."""
from __future__ import annotations

import logging
import time
import uuid
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI, Request

from .config import load_settings, validate_production_config
from .mcp import bridge_manager, create_skills_session_manager
from .routes import intelligence, mcp as mcp_routes, skills
from .skills import registry


def _configure_logging() -> None:
    logging.basicConfig(
        level=logging.INFO,
        format="ts=%(asctime)s level=%(levelname)s logger=%(name)s msg=%(message)s",
    )


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncIterator[None]:
    cfg = load_settings()
    validate_production_config(cfg)
    registry.discover_builtins()
    session_manager = create_skills_session_manager()
    app.state.mcp_skills_session_manager = session_manager
    logging.getLogger("standly.ai").info(
        "started mode=%s skills=%d", cfg.mode, len(registry.list_metadata())
    )
    async with session_manager.run():
        try:
            yield
        finally:
            await bridge_manager.shutdown()


def create_app() -> FastAPI:
    _configure_logging()
    app = FastAPI(title="Standly AI & Skills Service", version="1.0.0", lifespan=lifespan)

    @app.middleware("http")
    async def request_logging(request: Request, call_next):
        req_id = request.headers.get("x-request-id") or str(uuid.uuid4())
        started = time.perf_counter()
        response = await call_next(request)
        elapsed_ms = round((time.perf_counter() - started) * 1000.0, 2)
        response.headers["X-Request-Id"] = req_id
        # Never log raw transcripts, MCP secrets, or internal tokens (CLAUDE.md rule 8).
        logging.getLogger("standly.ai.http").info(
            "request_id=%s method=%s path=%s status=%d duration_ms=%.2f",
            req_id,
            request.method,
            request.url.path,
            response.status_code,
            elapsed_ms,
        )
        return response

    app.include_router(skills.router)
    app.include_router(intelligence.router)
    app.include_router(mcp_routes.router)

    @app.get("/health", tags=["meta"])
    def health() -> dict:
        return {"status": "ok", "service": "standly-ai", "skills_loaded": len(registry.list_metadata())}

    @app.get("/ready", tags=["meta"])
    def ready() -> dict:
        return {"status": "ready", "skills_loaded": len(registry.list_metadata())}

    return app


app = create_app()
