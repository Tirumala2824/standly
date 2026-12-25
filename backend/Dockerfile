# syntax=docker/dockerfile:1

FROM python:3.12-slim AS builder

WORKDIR /build

RUN python -m venv /opt/venv
ENV PATH="/opt/venv/bin:$PATH"

COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt

FROM python:3.12-slim AS runner

WORKDIR /app

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PATH="/opt/venv/bin:$PATH" \
    STANDLY_SKIP_DOTENV=1 \
    STANDLY_DB_PATH=/data/standly.db

RUN groupadd --system --gid 1001 standly \
    && useradd --system --uid 1001 --gid standly --home-dir /app --shell /usr/sbin/nologin standly \
    && mkdir -p /data \
    && chown -R standly:standly /data /app

COPY --from=builder /opt/venv /opt/venv
COPY --chown=standly:standly app ./app

USER standly

EXPOSE 8000

HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
    CMD python -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8000/api/health', timeout=3)"

CMD ["uvicorn", "app.main:app", "--host", "0.0.0.0", "--port", "8000"]
