"""Lightweight JSON Schema validation for plugin configs and skill/plugin inputs."""
from __future__ import annotations

from typing import Any


class SchemaValidationError(ValueError):
    """Raised when an input or configuration object violates a JSON schema."""


_TYPE_MAP: dict[str, tuple[type, ...]] = {
    "string": (str,),
    "integer": (int,),
    "number": (int, float),
    "boolean": (bool,),
    "object": (dict,),
    "array": (list,),
    "null": (type(None),),
}


def _matches_type(value: Any, expected: str | list[str]) -> bool:
    types = [expected] if isinstance(expected, str) else list(expected)
    for t in types:
        if t == "integer" and isinstance(value, bool):
            continue
        if t == "number" and isinstance(value, bool):
            continue
        py_types = _TYPE_MAP.get(t)
        if py_types and isinstance(value, py_types):
            return True
    return False


def validate_json_schema(data: Any, schema: dict[str, Any], *, path: str = "root") -> None:
    """Validate `data` against a practical subset of JSON Schema Draft-07."""
    if not schema:
        return

    expected_type = schema.get("type")
    if expected_type is not None and not _matches_type(data, expected_type):
        raise SchemaValidationError(
            f"{path}: expected type {expected_type}, got {type(data).__name__}"
        )

    if "enum" in schema and data not in schema["enum"]:
        raise SchemaValidationError(f"{path}: value {data!r} must be one of {schema['enum']}")

    if isinstance(data, str):
        min_len = schema.get("minLength")
        max_len = schema.get("maxLength")
        if min_len is not None and len(data) < min_len:
            raise SchemaValidationError(f"{path}: string length must be >= {min_len}")
        if max_len is not None and len(data) > max_len:
            raise SchemaValidationError(f"{path}: string length must be <= {max_len}")

    if isinstance(data, (int, float)) and not isinstance(data, bool):
        minimum = schema.get("minimum")
        maximum = schema.get("maximum")
        if minimum is not None and data < minimum:
            raise SchemaValidationError(f"{path}: value must be >= {minimum}")
        if maximum is not None and data > maximum:
            raise SchemaValidationError(f"{path}: value must be <= {maximum}")

    if isinstance(data, dict):
        required = schema.get("required", [])
        for key in required:
            if key not in data or data[key] is None:
                # Allow explicit null only if property schema allows null
                prop_schema = (schema.get("properties") or {}).get(key, {})
                prop_type = prop_schema.get("type")
                if key in data and data[key] is None and isinstance(prop_type, list) and "null" in prop_type:
                    continue
                raise SchemaValidationError(f"{path}.{key}: required field is missing")

        properties = schema.get("properties") or {}
        if schema.get("additionalProperties") is False:
            unknown = set(data.keys()) - set(properties.keys())
            if unknown:
                raise SchemaValidationError(
                    f"{path}: unexpected properties {sorted(unknown)}"
                )

        for key, prop_schema in properties.items():
            if key in data:
                validate_json_schema(data[key], prop_schema, path=f"{path}.{key}")

    if isinstance(data, list):
        item_schema = schema.get("items")
        if isinstance(item_schema, dict):
            for idx, item in enumerate(data):
                validate_json_schema(item, item_schema, path=f"{path}[{idx}]")
