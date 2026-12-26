"""Tests for HTTP body size caps, Pydantic schema bounds, and Dockerfile uvicorn flags."""
from __future__ import annotations

from pathlib import Path

from fastapi.testclient import TestClient

from app.auth import INTERNAL_TOKEN_HEADER, expected_internal_token
from app.main import create_app
from app.schemas import (
    MAX_COLLECTION_ITEMS,
    MAX_DICT_KEYS,
    MAX_NAME_LENGTH,
    MAX_SKILL_INPUT_BYTES,
    MAX_TEXT_LENGTH,
)


def _headers() -> dict[str, str]:
    return {INTERNAL_TOKEN_HEADER: expected_internal_token()}


def test_http_middleware_rejects_oversized_content_length_with_413() -> None:
    app = create_app(max_request_body_bytes=512)
    client = TestClient(app)
    resp = client.post(
        "/internal/intelligence/redact",
        headers=_headers(),
        json={"text": "a" * 1024},
    )
    assert resp.status_code == 413
    assert resp.json()["detail"] == "Request body too large"


def test_http_middleware_rejects_oversized_chunked_body_with_413() -> None:
    app = create_app(max_request_body_bytes=256)
    client = TestClient(app)

    def body_chunks():
        yield b'{"text": "'
        yield b"x" * 200
        yield b"y" * 200
        yield b'"}'

    resp = client.post(
        "/internal/intelligence/redact",
        headers={**_headers(), "content-type": "application/json"},
        content=body_chunks(),
    )
    assert resp.status_code == 413
    assert resp.json()["detail"] == "Request body too large"


def test_redact_request_rejects_oversized_text_with_422() -> None:
    app = create_app(max_request_body_bytes=2 * 1024 * 1024)
    client = TestClient(app)
    resp = client.post(
        "/internal/intelligence/redact",
        headers=_headers(),
        json={"text": "a" * (MAX_TEXT_LENGTH + 1)},
    )
    assert resp.status_code == 422


def test_extract_request_rejects_oversized_fields_and_collections_with_422() -> None:
    app = create_app(max_request_body_bytes=2 * 1024 * 1024)
    client = TestClient(app)

    # Oversized transcript
    resp = client.post(
        "/internal/intelligence/extract",
        headers=_headers(),
        json={
            "transcript": "a" * (MAX_TEXT_LENGTH + 1),
            "employee_name": "Rahul Mehta",
        },
    )
    assert resp.status_code == 422

    # Oversized employee_name
    resp = client.post(
        "/internal/intelligence/extract",
        headers=_headers(),
        json={
            "transcript": "Finished login page.",
            "employee_name": "R" * (MAX_NAME_LENGTH + 1),
        },
    )
    assert resp.status_code == 422

    # Oversized known_names collection
    resp = client.post(
        "/internal/intelligence/extract",
        headers=_headers(),
        json={
            "transcript": "Finished login page.",
            "employee_name": "Rahul Mehta",
            "known_names": [f"User {i}" for i in range(MAX_COLLECTION_ITEMS + 1)],
        },
    )
    assert resp.status_code == 422

    # Oversized roster dict
    resp = client.post(
        "/internal/intelligence/extract",
        headers=_headers(),
        json={
            "transcript": "Finished login page.",
            "employee_name": "Rahul Mehta",
            "roster": {str(i): f"User {i}" for i in range(MAX_COLLECTION_ITEMS + 1)},
        },
    )
    assert resp.status_code == 422


def test_skill_execute_request_rejects_oversized_input_with_422() -> None:
    app = create_app(max_request_body_bytes=2 * 1024 * 1024)
    client = TestClient(app)

    # Too many top-level keys
    resp = client.post(
        "/internal/skills/blocker-clustering/execute",
        headers=_headers(),
        json={"input": {f"k{i}": i for i in range(MAX_DICT_KEYS + 1)}},
    )
    assert resp.status_code == 422

    # Serialized input exceeds byte cap
    resp = client.post(
        "/internal/skills/blocker-clustering/execute",
        headers=_headers(),
        json={"input": {"blob": "z" * (MAX_SKILL_INPUT_BYTES + 100)}},
    )
    assert resp.status_code == 422


def test_dockerfile_sets_uvicorn_concurrency_and_timeout_flags() -> None:
    dockerfile = (Path(__file__).resolve().parents[1] / "Dockerfile").read_text(encoding="utf-8")
    assert "--limit-concurrency" in dockerfile
    assert "--timeout-keep-alive" in dockerfile
    assert "--timeout-graceful-shutdown" in dockerfile
