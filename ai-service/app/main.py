"""FastAPI entrypoint for the Standly Python AI & Skills microservice."""
from __future__ import annotations

import logging
import time
import uuid
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse

from .config import load_settings, validate_production_config
from .routes import intelligence, mcp_server, skills
from .skills import SkillRegistry, registry


def _configure_logging() -> None:
    logging.basicConfig(
        level=logging.INFO,
        format="ts=%(asctime)s level=%(levelname)s logger=%(name)s msg=%(message)s",
    )


def _make_lifespan(skill_registry: SkillRegistry):
    @asynccontextmanager
    async def lifespan(_: FastAPI) -> AsyncIterator[None]:
        cfg = load_settings()
        validate_production_config(cfg)
        skill_registry.configure(default_timeout_seconds=cfg.skill_timeout_seconds)
        await skill_registry.startup()
        logging.getLogger("standly.ai").info(
            "started mode=%s skills=%d", cfg.mode, len(skill_registry.list_metadata())
        )
        try:
            yield
        finally:
            await skill_registry.shutdown()

    return lifespan


def create_app(skill_registry: SkillRegistry | None = None) -> FastAPI:
    _configure_logging()
    active_registry = skill_registry if skill_registry is not None else registry
    app = FastAPI(
        title="Standly AI & Skills Service",
        version="1.0.0",
        lifespan=_make_lifespan(active_registry),
    )
    app.state.skill_registry = active_registry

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
    app.include_router(intelligence.router)
    app.include_router(mcp_server.router)

    @app.get("/health", tags=["meta"])
    async def health() -> dict:
        skill_health = await active_registry.check_health()
        unhealthy = [
            sid for sid, info in skill_health.items() if info.get("enabled", True) and not info.get("healthy", False)
        ]
        return {
            "status": "ok" if not unhealthy else "degraded",
            "service": "standly-ai",
            "skills_loaded": len(skill_health),
            "skills": skill_health,
        }

    @app.get("/ready", tags=["meta"])
    async def ready() -> JSONResponse:
        skill_health = await active_registry.check_health()
        unhealthy = [
            sid for sid, info in skill_health.items() if info.get("enabled", True) and not info.get("healthy", False)
        ]
        if unhealthy:
            return JSONResponse(
                status_code=503,
                content={
                    "status": "not_ready",
                    "service": "standly-ai",
                    "skills_loaded": len(skill_health),
                    "skills": skill_health,
                    "unhealthy_skills": unhealthy,
                },
            )
        return JSONResponse(
            status_code=200,
            content={
                "status": "ready",
                "service": "standly-ai",
                "skills_loaded": len(skill_health),
                "skills": skill_health,
            },
        )

    return app


app = create_app()
