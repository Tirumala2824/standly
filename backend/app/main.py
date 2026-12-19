from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI
from fastapi.middleware.cors import CORSMiddleware

from . import config
from .db import connect, init_db
from .routes import calls, data, employees, webhooks


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncIterator[None]:
    conn = connect(config.settings.db_path)
    init_db(conn)
    conn.close()
    yield


def create_app() -> FastAPI:
    app = FastAPI(title="Standly API", version="2.0.0", lifespan=lifespan)
    app.add_middleware(
        CORSMiddleware,
        allow_origins=list(config.settings.cors_origins),
        allow_methods=["*"],
        allow_headers=["*"],
    )
    for router in (employees.router, calls.router, webhooks.router, data.router):
        app.include_router(router)

    @app.get("/api/health", tags=["meta"])
    def health() -> dict:
        return {"status": "ok"}

    return app


app = create_app()
