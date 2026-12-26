#!/usr/bin/env python3
"""Verify schema parity between Rust OpenAPI (contracts/openapi.json) and Python ai-service."""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "ai-service"))

from app.main import app as ai_app  # noqa: E402

SHARED_SCHEMAS = [
    "ExtractRequest",
    "ExtractResponse",
    "ExtractedUpdate",
    "SkillMetadata",
    "SkillExecuteRequest",
    "SkillExecuteResponse",
    "RedactRequest",
    "RedactResponse",
]


def main() -> int:
    rust_spec_path = ROOT / "contracts" / "openapi.json"
    if not rust_spec_path.exists():
        print(f"ERROR: {rust_spec_path} does not exist. Run export-openapi first.", file=sys.stderr)
        return 1

    rust_schemas = json.loads(rust_spec_path.read_text(encoding="utf-8")).get("components", {}).get("schemas", {})
    py_schemas = ai_app.openapi().get("components", {}).get("schemas", {})

    errors: list[str] = []
    for name in SHARED_SCHEMAS:
        if name not in rust_schemas:
            errors.append(f"Missing schema '{name}' in Rust OpenAPI ({rust_spec_path})")
            continue
        if name not in py_schemas:
            errors.append(f"Missing schema '{name}' in Python ai-service OpenAPI")
            continue

        rust_props = set(rust_schemas[name].get("properties", {}).keys())
        py_props = set(py_schemas[name].get("properties", {}).keys())
        if rust_props != py_props:
            only_rust = sorted(rust_props - py_props)
            only_py = sorted(py_props - rust_props)
            errors.append(
                f"Schema '{name}' property mismatch: only_in_rust={only_rust}, only_in_python={only_py}"
            )

        # Ensure every field Python requires is also serialized by Rust
        py_required = set(py_schemas[name].get("required", []))
        missing_in_rust = sorted(py_required - rust_props)
        if missing_in_rust:
            errors.append(f"Schema '{name}' missing Python-required fields in Rust: {missing_in_rust}")

    if errors:
        print("AI contract verification FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(f"OK: Verified {len(SHARED_SCHEMAS)} shared Rust <-> Python AI contract schemas.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
