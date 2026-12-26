"""FastAPI entrypoint for the Standly Python AI, Plugins, Skills, MCP & Voice microservice."""
from __future__ import annotations

import logging
import time
import uuid
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse
from standly_extensions import plugin_registry

from .config import load_settings, validate_production_config
from .mcp_adapter import SkillMcpAdapter
from .providers import (
    clear_shared_http_client,
    create_http_client,
    reset_request_http_client,
    set_request_http_client,
    set_shared_http_client,
)
from .routes import intelligence, mcp, mcp_server, plugins, skills, voice
from .skills import SkillRegistry, registry


def _configure_logging() -> None:
    logging.basicConfig(
        level=logging.INFO,
        format="ts=%(asctime)s level=%(levelname)s logger=%(name)s msg=%(message)s",
    )


def _plugins_loaded() -> int:
    plugin_registry.discover_builtins()
    return len(plugin_registry.list_manifests())


def _make_lifespan(skill_registry: SkillRegistry):
    @asynccontextmanager
    async def lifespan(app: FastAPI) -> AsyncIterator[None]:
        cfg = load_settings()
        validate_production_config(cfg)
        http_client = create_http_client(timeout=cfg.llm_timeout_seconds)
        app.state.llm_http_client = http_client
        set_shared_http_client(http_client)
        try:
            skill_registry.configure(default_timeout_seconds=cfg.skill_timeout_seconds)
            await skill_registry.startup()
            plugin_registry.discover_builtins()
            plugin_registry.initialize_all()
            logging.getLogger("standly.ai").info(
                "started mode=%s skills=%d plugins=%d",
                cfg.mode,
                len(skill_registry.list_metadata()),
                _plugins_loaded(),
            )
            yield
        finally:
            plugin_registry.shutdown_all()
            await skill_registry.shutdown()
            clear_shared_http_client(http_client)
            app.state.llm_http_client = None
            await http_client.aclose()
            logging.getLogger("standly.ai").info("shutdown complete")

    return lifespan


def create_app(skill_registry: SkillRegistry | None = None) -> FastAPI:
    _configure_logging()
    active_registry = skill_registry if skill_registry is not None else registry
    app = FastAPI(
        title="Standly AI, Plugins, Skills, MCP & Voice Service",
        version="2.0.0",
        lifespan=_make_lifespan(active_registry),
    )
    app.state.skill_registry = active_registry
    app.state.mcp_adapter = SkillMcpAdapter(active_registry)
    app.state.llm_http_client = None

    @app.middleware("http")
    async def request_logging(request: Request, call_next):
        req_id = request.headers.get("x-request-id") or str(uuid.uuid4())
        started = time.perf_counter()
        app_http_client = getattr(request.app.state, "llm_http_client", None)
        token = set_request_http_client(app_http_client) if app_http_client is not None else None
        try:
            response = await call_next(request)
        finally:
            if token is not None:
                reset_request_http_client(token)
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
            "plugins_loaded": _plugins_loaded(),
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
                    "plugins_loaded": _plugins_loaded(),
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
                "plugins_loaded": _plugins_loaded(),
                "skills": skill_health,
            },
        )

    return app


app = create_app()
