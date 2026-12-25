"""FastAPI entrypoint for the Standly Python AI, Plugins, Skills, MCP & Voice microservice."""
from __future__ import annotations

import logging
import time
import uuid
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI, Request
from standly_extensions import plugin_registry

from .config import load_settings, validate_production_config
from .routes import intelligence, mcp, plugins, skills, voice
from .skills import registry as skill_registry


def _configure_logging() -> None:
    logging.basicConfig(
        level=logging.INFO,
        format="ts=%(asctime)s level=%(levelname)s logger=%(name)s msg=%(message)s",
    )


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    cfg = load_settings()
    validate_production_config(cfg)
    skill_registry.discover_builtins()
    skill_registry.initialize_all()
    plugin_registry.discover_builtins()
    plugin_registry.initialize_all()
    logging.getLogger("standly.ai").info(
        "started mode=%s skills=%d plugins=%d",
        cfg.mode,
        len(skill_registry.list_metadata()),
        len(plugin_registry.list_manifests()),
    )
    try:
        yield
    finally:
        plugin_registry.shutdown_all()
        skill_registry.shutdown_all()
        logging.getLogger("standly.ai").info("shutdown complete")


def create_app() -> FastAPI:
    _configure_logging()
    app = FastAPI(title="Standly AI, Plugins & MCP Service", version="2.0.0", lifespan=lifespan)

    @app.middleware("http")
    async def request_logging(request: Request, call_next):
        req_id = request.headers.get("x-request-id") or str(uuid.uuid4())
        started = time.perf_counter()
        response = await call_next(request)
        elapsed_ms = round((time.perf_counter() - started) * 1000.0, 2)
        response.headers["X-Request-Id"] = req_id
        # Never log raw transcripts or internal tokens (CLAUDE.md rule 8).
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
    app.include_router(plugins.router)
    app.include_router(mcp.router)
    app.include_router(voice.router)
    app.include_router(intelligence.router)

    @app.get("/health", tags=["meta"])
    def health() -> dict:
        return {
            "status": "ok",
            "service": "standly-ai",
            "skills_loaded": len(skill_registry.list_metadata()),
            "plugins_loaded": len(plugin_registry.list_manifests()),
        }

    @app.get("/ready", tags=["meta"])
    def ready() -> dict:
        return {
            "status": "ready",
            "skills_loaded": len(skill_registry.list_metadata()),
            "plugins_loaded": len(plugin_registry.list_manifests()),
        }

    return app


app = create_app()
