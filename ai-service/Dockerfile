# syntax=docker/dockerfile:1

FROM python:3.12-slim AS builder
WORKDIR /build
RUN python -m venv /opt/venv
ENV PATH="/opt/venv/bin:$PATH"
COPY ai-service/requirements.txt ./ai-service/requirements.txt
RUN pip install --no-cache-dir -r ./ai-service/requirements.txt
COPY packages ./packages
COPY ai-service/pyproject.toml ./ai-service/pyproject.toml
COPY ai-service/app ./ai-service/app
RUN pip install --no-cache-dir --no-deps \
    ./packages/standly-core \
    ./packages/standly-extensions \
    ./packages/standly-mcp \
    ./ai-service

FROM python:3.12-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 1001 --create-home standly

WORKDIR /app
COPY --from=builder /opt/venv /opt/venv
COPY ai-service/app ./app
RUN chown -R standly:standly /app

USER standly
ENV PATH="/opt/venv/bin:$PATH" \
    PYTHONUNBUFFERED=1 \
    PYTHONDONTWRITEBYTECODE=1

EXPOSE 8001
HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8001/health || exit 1

CMD ["uvicorn", "app.main:app", "--host", "0.0.0.0", "--port", "8001"]
