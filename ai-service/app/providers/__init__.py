"""Pluggable extraction model providers for Standly AI service."""
from __future__ import annotations

from . import anthropic as _anthropic  # noqa: F401
from . import gemini as _gemini  # noqa: F401
from . import openai as _openai  # noqa: F401
from . import rules as _rules  # noqa: F401
from .base import (
    DEFAULT_HTTP_LIMITS,
    AsyncLLMFn,
    ModelProvider,
    ProviderError,
    ProviderNotFoundError,
    ProviderRegistry,
    build_llm_fn,
    build_system_prompt,
    build_user_prompt,
    clear_shared_http_client,
    create_http_client,
    get_shared_http_client,
    register_provider,
    registry,
    reset_request_http_client,
    resolve_http_client,
    set_request_http_client,
    set_shared_http_client,
)

__all__ = [
    "DEFAULT_HTTP_LIMITS",
    "AsyncLLMFn",
    "ModelProvider",
    "ProviderError",
    "ProviderNotFoundError",
    "ProviderRegistry",
    "build_llm_fn",
    "build_system_prompt",
    "build_user_prompt",
    "clear_shared_http_client",
    "create_http_client",
    "get_shared_http_client",
    "register_provider",
    "registry",
    "reset_request_http_client",
    "resolve_http_client",
    "set_request_http_client",
    "set_shared_http_client",
]
