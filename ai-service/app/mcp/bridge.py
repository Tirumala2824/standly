"""Async MCP bridge manager using the official Python `mcp` SDK.

Manages Streamable HTTP and stdio client sessions, capability discovery,
runtime JSON Schema validation, in-flight request cancellation, and clean
subprocess shutdown. Never logs decrypted secrets or auth headers.
"""
from __future__ import annotations

import asyncio
import hashlib
import json
import logging
import os
import re
import time
import uuid
from contextlib import AsyncExitStack
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import jsonschema
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.client.streamable_http import create_mcp_http_client, streamable_http_client
import mcp.types as types

from ..config import load_settings

logger = logging.getLogger("standly.ai.mcp")

_FORBIDDEN_CMD_CHARS = re.compile(r"[;&|`$><\r\n]")
_SAFE_ENV_PASSTHROUGH = ("PATH", "HOME", "LANG", "LC_ALL", "TMPDIR", "PYTHONPATH", "VIRTUAL_ENV")


class McpBridgeError(RuntimeError):
    """Raised when an MCP transport or protocol operation fails."""


class McpValidationError(ValueError):
    """Raised when MCP server config or tool arguments fail validation."""


class StdioCommandNotAllowedError(McpValidationError):
    """Raised when a stdio command is not in the configured allowlist."""


@dataclass(frozen=True)
class McpServerSpec:
    server_id: str
    transport: str  # "streamable_http" | "stdio"
    endpoint_url: str | None = None
    command: str | None = None
    args: tuple[str, ...] = ()
    headers: dict[str, str] = field(default_factory=dict)
    secrets: dict[str, str] = field(default_factory=dict)
    timeout_seconds: float = 30.0

    def fingerprint(self) -> str:
        """Stable hash of connection parameters (without ever logging raw secrets)."""
        payload = json.dumps(
            {
                "server_id": self.server_id,
                "transport": self.transport,
                "endpoint_url": self.endpoint_url,
                "command": self.command,
                "args": list(self.args),
                "headers": sorted(self.headers.items()),
                "secrets": sorted(self.secrets.items()),
            },
            sort_keys=True,
        ).encode("utf-8")
        return hashlib.sha256(payload).hexdigest()


@dataclass
class _ManagedSession:
    server_id: str
    fingerprint: str
    stack: AsyncExitStack
    session: ClientSession
    init_result: types.InitializeResult
    tools: list[dict[str, Any]] = field(default_factory=list)


def validate_stdio_command(command: str, allowlist: tuple[str, ...] | None = None) -> str:
    """Validate that a stdio executable is permitted by the strict allowlist."""
    cmd = (command or "").strip()
    if not cmd:
        raise StdioCommandNotAllowedError("stdio command must not be empty")
    if _FORBIDDEN_CMD_CHARS.search(cmd):
        raise StdioCommandNotAllowedError("stdio command contains forbidden shell characters")
    if ".." in Path(cmd).parts:
        raise StdioCommandNotAllowedError("stdio command must not contain path traversal")

    allowed = allowlist if allowlist is not None else load_settings().mcp_stdio_allowlist
    if not allowed:
        raise StdioCommandNotAllowedError("stdio MCP servers are disabled (empty allowlist)")

    cmd_name = Path(cmd).name
    allowed_set = set(allowed)
    if cmd not in allowed_set and cmd_name not in allowed_set:
        raise StdioCommandNotAllowedError(
            f"stdio command '{cmd_name}' is not in STANDLY_MCP_STDIO_ALLOWLIST"
        )
    return cmd


def validate_tool_arguments(arguments: dict[str, Any], input_schema: dict[str, Any] | None) -> None:
    """Validate tool call arguments against the tool's JSON Schema."""
    if not input_schema:
        return
    try:
        validator = jsonschema.Draft202012Validator(input_schema)
        errors = sorted(validator.iter_errors(arguments), key=lambda e: list(e.path))
    except jsonschema.SchemaError as exc:
        raise McpValidationError(f"Invalid tool input schema: {exc.message}") from exc
    if errors:
        first = errors[0]
        loc = ".".join(str(p) for p in first.path) or "$"
        raise McpValidationError(f"Tool input validation failed at {loc}: {first.message}")


def _build_http_headers(headers: dict[str, str], secrets: dict[str, str]) -> dict[str, str]:
    merged: dict[str, str] = {str(k): str(v) for k, v in headers.items() if str(k).strip()}
    for key, val in secrets.items():
        if not val:
            continue
        lk = key.strip().lower()
        if lk in ("bearer_token", "token", "access_token") and "Authorization" not in merged:
            merged["Authorization"] = f"Bearer {val}"
        elif lk == "api_key" and "X-API-Key" not in merged:
            merged["X-API-Key"] = val
        elif lk.startswith("header:"):
            hdr_name = key.split(":", 1)[1].strip()
            if hdr_name:
                merged[hdr_name] = val
    return merged


def _build_stdio_env(secrets: dict[str, str]) -> dict[str, str]:
    env: dict[str, str] = {}
    for key in _SAFE_ENV_PASSTHROUGH:
        val = os.environ.get(key)
        if val is not None:
            env[key] = val
    for key, val in secrets.items():
        if not key or not val:
            continue
        env_key = key.split(":", 1)[1].strip() if key.lower().startswith("env:") else key.strip()
        if env_key:
            env[env_key] = val
    return env


def _serialize_tool(tool: types.Tool) -> dict[str, Any]:
    return {
        "name": tool.name,
        "title": getattr(tool, "title", None),
        "description": tool.description or "",
        "input_schema": tool.input_schema if isinstance(tool.input_schema, dict) else {"type": "object"},
        "output_schema": tool.output_schema if isinstance(getattr(tool, "output_schema", None), dict) else None,
    }


def _serialize_content_block(block: Any) -> dict[str, Any]:
    if hasattr(block, "model_dump"):
        return block.model_dump(by_alias=True, mode="json", exclude_none=True)
    return {"type": "text", "text": str(block)}


class McpBridgeManager:
    """Manages async MCP client sessions, tool discovery, calls, and cancellation."""

    def __init__(self) -> None:
        self._sessions: dict[str, _ManagedSession] = {}
        self._inflight: dict[str, asyncio.Task[Any]] = {}
        self._session_lock = asyncio.Lock()

    async def _open_session(self, spec: McpServerSpec) -> _ManagedSession:
        transport = (spec.transport or "").strip().lower()
        stack = AsyncExitStack()
        try:
            if transport == "streamable_http":
                url = (spec.endpoint_url or "").strip()
                if not url or not (url.startswith("http://") or url.startswith("https://")):
                    raise McpValidationError("streamable_http requires a valid http(s) endpoint_url")
                http_headers = _build_http_headers(spec.headers, spec.secrets)
                http_client = await stack.enter_async_context(
                    create_mcp_http_client(headers=http_headers)
                )
                read_stream, write_stream = await stack.enter_async_context(
                    streamable_http_client(url, http_client=http_client)
                )
            elif transport == "stdio":
                cmd = validate_stdio_command(spec.command or "")
                env = _build_stdio_env(spec.secrets)
                params = StdioServerParameters(command=cmd, args=list(spec.args), env=env)
                read_stream, write_stream = await stack.enter_async_context(stdio_client(params))
            else:
                raise McpValidationError(
                    f"Unsupported MCP transport '{spec.transport}'. Expected 'streamable_http' or 'stdio'."
                )

            session = await stack.enter_async_context(
                ClientSession(read_stream, write_stream)
            )
            init_result = await asyncio.wait_for(
                session.initialize(),
                timeout=max(1.0, spec.timeout_seconds),
            )
            tools_resp = await asyncio.wait_for(
                session.list_tools(),
                timeout=max(1.0, spec.timeout_seconds),
            )
            tools = [_serialize_tool(t) for t in tools_resp.tools]
            logger.info(
                "mcp_session_opened server_id=%s transport=%s tools=%d",
                spec.server_id,
                transport,
                len(tools),
            )
            return _ManagedSession(
                server_id=spec.server_id,
                fingerprint=spec.fingerprint(),
                stack=stack,
                session=session,
                init_result=init_result,
                tools=tools,
            )
        except Exception:
            await stack.aclose()
            raise

    async def _get_or_create_session(self, spec: McpServerSpec, *, force_refresh: bool = False) -> _ManagedSession:
        fp = spec.fingerprint()
        async with self._session_lock:
            existing = self._sessions.get(spec.server_id)
            if existing is not None and not force_refresh and existing.fingerprint == fp:
                return existing
            if existing is not None:
                self._sessions.pop(spec.server_id, None)
                try:
                    await existing.stack.aclose()
                except Exception:
                    logger.warning("mcp_session_close_error server_id=%s", spec.server_id)
            managed = await self._open_session(spec)
            self._sessions[spec.server_id] = managed
            return managed

    async def test_and_discover(self, spec: McpServerSpec) -> dict[str, Any]:
        started = time.perf_counter()
        managed = await self._get_or_create_session(spec, force_refresh=True)
        latency_ms = round((time.perf_counter() - started) * 1000.0, 2)
        init = managed.init_result
        server_info = (
            init.server_info.model_dump(by_alias=True, mode="json", exclude_none=True)
            if init.server_info
            else {}
        )
        capabilities = (
            init.capabilities.model_dump(by_alias=True, mode="json", exclude_none=True)
            if init.capabilities
            else {}
        )
        return {
            "ok": True,
            "message": f"Connected via {spec.transport}; discovered {len(managed.tools)} tools",
            "protocol_version": init.protocol_version,
            "server_info": server_info,
            "capabilities": capabilities,
            "tools": managed.tools,
            "latency_ms": latency_ms,
        }

    async def list_tools(self, spec: McpServerSpec, *, refresh: bool = False) -> list[dict[str, Any]]:
        managed = await self._get_or_create_session(spec, force_refresh=refresh)
        if refresh:
            resp = await asyncio.wait_for(
                managed.session.list_tools(),
                timeout=max(1.0, spec.timeout_seconds),
            )
            managed.tools = [_serialize_tool(t) for t in resp.tools]
        return list(managed.tools)

    async def call_tool(
        self,
        spec: McpServerSpec,
        tool_name: str,
        arguments: dict[str, Any],
        *,
        call_id: str | None = None,
        timeout_seconds: float | None = None,
        input_schema: dict[str, Any] | None = None,
    ) -> dict[str, Any]:
        cid = (call_id or "").strip() or f"mcp-{uuid.uuid4().hex[:12]}"
        effective_timeout = (
            float(timeout_seconds)
            if timeout_seconds is not None and timeout_seconds > 0
            else spec.timeout_seconds
        )
        managed = await self._get_or_create_session(spec)

        # Resolve tool schema from discovered catalog if not explicitly passed
        schema = input_schema
        if schema is None:
            for t in managed.tools:
                if t["name"] == tool_name:
                    schema = t.get("input_schema")
                    break
        validate_tool_arguments(arguments, schema)

        started = time.perf_counter()

        async def _invoke() -> types.CallToolResult:
            res = await managed.session.call_tool(
                tool_name,
                arguments=arguments,
                read_timeout_seconds=effective_timeout,
            )
            if not isinstance(res, types.CallToolResult):
                raise McpBridgeError(f"Unexpected MCP tool result type: {type(res).__name__}")
            return res

        task = asyncio.create_task(_invoke(), name=f"mcp-call-{cid}")
        self._inflight[cid] = task
        try:
            result = await task
        except asyncio.CancelledError:
            logger.info("mcp_call_cancelled call_id=%s server_id=%s tool=%s", cid, spec.server_id, tool_name)
            raise
        finally:
            self._inflight.pop(cid, None)

        duration_ms = round((time.perf_counter() - started) * 1000.0, 2)
        return {
            "ok": not bool(result.is_error),
            "call_id": cid,
            "tool_name": tool_name,
            "is_error": bool(result.is_error),
            "content": [_serialize_content_block(c) for c in (result.content or [])],
            "structured_content": getattr(result, "structured_content", None),
            "duration_ms": duration_ms,
        }

    async def cancel_call(self, call_id: str, reason: str | None = None) -> bool:
        """Cancel an in-flight MCP tool call, causing the SDK to emit notifications/cancelled."""
        task = self._inflight.get(call_id)
        if task is None or task.done():
            return False
        logger.info("mcp_cancel_requested call_id=%s reason=%s", call_id, reason or "user_cancelled")
        task.cancel()
        try:
            await asyncio.wait_for(asyncio.shield(task), timeout=2.0)
        except (asyncio.CancelledError, asyncio.TimeoutError, Exception):
            pass
        return True

    async def disconnect_server(self, server_id: str) -> bool:
        async with self._session_lock:
            managed = self._sessions.pop(server_id, None)
        if managed is None:
            return False
        try:
            await managed.stack.aclose()
        except Exception:
            logger.warning("mcp_disconnect_error server_id=%s", server_id)
        logger.info("mcp_session_disconnected server_id=%s", server_id)
        return True

    async def shutdown(self) -> None:
        """Cancel all in-flight calls and cleanly close all sessions and stdio subprocesses."""
        for call_id, task in list(self._inflight.items()):
            if not task.done():
                task.cancel()
        self._inflight.clear()

        async with self._session_lock:
            sessions = list(self._sessions.values())
            self._sessions.clear()
        for managed in sessions:
            try:
                await managed.stack.aclose()
            except Exception:
                logger.warning("mcp_shutdown_close_error server_id=%s", managed.server_id)
        logger.info("mcp_bridge_shutdown closed_sessions=%d", len(sessions))


bridge_manager = McpBridgeManager()
