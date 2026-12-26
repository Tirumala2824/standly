"""Pluggable extraction model providers for Standly AI service."""
from __future__ import annotations

from . import anthropic as _anthropic  # noqa: F401
from . import gemini as _gemini  # noqa: F401
from . import openai as _openai  # noqa: F401
from . import rules as _rules  # noqa: F401
from .base import (
    ModelProvider,
    ProviderError,
    ProviderNotFoundError,
    ProviderRegistry,
    build_llm_fn,
    build_system_prompt,
    build_user_prompt,
    register_provider,
    registry,
)

__all__ = [
    "ModelProvider",
    "ProviderError",
    "ProviderNotFoundError",
    "ProviderRegistry",
    "build_llm_fn",
    "build_system_prompt",
    "build_user_prompt",
    "register_provider",
    "registry",
]
