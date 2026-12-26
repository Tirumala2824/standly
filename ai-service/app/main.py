"""FastAPI entrypoint for the Standly Python AI, Plugins, Skills, MCP & Voice microservice."""
from __future__ import annotations

import logging
import time
import uuid
from collections.abc import AsyncIterator, Awaitable, Callable
from contextlib import asynccontextmanager
from typing import Any

from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse
from standly_extensions import plugin_registry

from .config import load_settings, validate_production_config
from .mcp_adapter import SkillMcpAdapter
from .routes import intelligence, mcp, mcp_server, plugins, skills, voice
from .skills import SkillRegistry, registry

ASGIReceive = Callable[[], Awaitable[dict[str, Any]]]
ASGISend = Callable[[dict[str, Any]], Awaitable[None]]
ASGIApp = Callable[[dict[str, Any], ASGIReceive, ASGISend], Awaitable[None]]


class RequestSizeLimitMiddleware:
    """Pure ASGI middleware capping request body bytes before downstream parsing."""

    def __init__(self, app: ASGIApp, max_body_bytes: int) -> None:
        self.app = app
        self.max_body_bytes = max_body_bytes

    async def __call__(self, scope: dict[str, Any], receive: ASGIReceive, send: ASGISend) -> None:
        if scope.get("type") != "http":
            await self.app(scope, receive, send)
            return

        for raw_name, raw_value in scope.get("headers", []):
            if raw_name.lower() == b"content-length":
                try:
                    declared = int(raw_value.decode("ascii").strip())
                except (UnicodeDecodeError, ValueError):
                    response = JSONResponse(
                        status_code=400,
                        content={"detail": "Invalid Content-Length header"},
                    )
                    await response(scope, receive, send)
                    return
                if declared > self.max_body_bytes:
                    response = JSONResponse(
                        status_code=413,
                        content={"detail": "Request body too large"},
                    )
                    await response(scope, receive, send)
                    return
                break

        method = str(scope.get("method", "GET")).upper()
        if method in ("GET", "HEAD", "OPTIONS"):
            await self.app(scope, receive, send)
            return

        chunks: list[bytes] = []
        bytes_received = 0
        more_body = True
        while more_body:
            message = await receive()
            msg_type = message.get("type")
            if msg_type == "http.disconnect":
                return
            if msg_type != "http.request":
                break
            chunk = message.get("body", b"")
            if chunk:
                bytes_received += len(chunk)
                if bytes_received > self.max_body_bytes:
                    response = JSONResponse(
                        status_code=413,
                        content={"detail": "Request body too large"},
                    )
                    await response(scope, receive, send)
                    return
                chunks.append(chunk)
            more_body = bool(message.get("more_body", False))

        buffered = b"".join(chunks)
        body_sent = False

        async def replay_receive() -> dict[str, Any]:
            nonlocal body_sent
            if not body_sent:
                body_sent = True
                return {"type": "http.request", "body": buffered, "more_body": False}
            return await receive()

        await self.app(scope, replay_receive, send)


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
    async def lifespan(_: FastAPI) -> AsyncIterator[None]:
        cfg = load_settings()
        validate_production_config(cfg)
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
        try:
            yield
        finally:
            plugin_registry.shutdown_all()
            await skill_registry.shutdown()
            logging.getLogger("standly.ai").info("shutdown complete")

    return lifespan


def create_app(
    skill_registry: SkillRegistry | None = None,
    max_request_body_bytes: int | None = None,
) -> FastAPI:
    _configure_logging()
    active_registry = skill_registry if skill_registry is not None else registry
    body_limit = (
        max_request_body_bytes
        if max_request_body_bytes is not None
        else load_settings().max_request_body_bytes
    )
    app = FastAPI(
        title="Standly AI, Plugins, Skills, MCP & Voice Service",
        version="2.0.0",
        lifespan=_make_lifespan(active_registry),
    )
    app.state.skill_registry = active_registry
    app.state.mcp_adapter = SkillMcpAdapter(active_registry)
    app.add_middleware(RequestSizeLimitMiddleware, max_body_bytes=body_limit)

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
