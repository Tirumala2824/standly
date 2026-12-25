"""Production Plugin protocol, registry, config validation, lifecycle, and HITL execution."""
from __future__ import annotations

import concurrent.futures
import importlib
import pkgutil
import time
from abc import ABC, abstractmethod
from types import ModuleType
from typing import Any

from standly_core import ProductRuleViolation, assert_no_performance_scoring

from .approval import build_approval_proposal, requires_approval_gate
from .contracts import (
    ExecutionContext,
    ExtensionHealth,
    LifecycleState,
    PluginExecuteResponse,
    PluginManifest,
)
from .validation import SchemaValidationError, validate_json_schema


class PluginError(Exception):
    """Raised when a plugin fails validation, lifecycle check, or execution."""


class PluginPermissionError(PermissionError):
    """Raised when a caller lacks required permissions to configure or execute a plugin."""


class PluginTimeoutError(TimeoutError):
    """Raised when plugin execution exceeds its configured timeout."""


class PluginNotFoundError(LookupError):
    """Raised when a requested plugin id is not registered."""


class Plugin(ABC):
    """Base interface for all Standly plugins with explicit lifecycle and configuration."""

    def __init__(self) -> None:
        self._config: dict[str, Any] = {}

    @property
    @abstractmethod
    def manifest(self) -> PluginManifest:
        """Declarative manifest describing this plugin, schemas, permissions, and safeguards."""

    @property
    def config(self) -> dict[str, Any]:
        return dict(self._config)

    def configure(self, config: dict[str, Any]) -> None:
        """Validate and apply plugin configuration."""
        validate_json_schema(config, self.manifest.config_schema, path="config")
        self._config = dict(config)

    def initialize(self) -> None:
        """Initialize plugin resources (connections, caches, clients)."""

    def shutdown(self) -> None:
        """Cleanly release plugin resources."""

    def health_check(self) -> ExtensionHealth:
        """Return health/readiness status for this plugin."""
        m = self.manifest
        return ExtensionHealth(
            id=m.id,
            ok=True,
            state=LifecycleState.ENABLED,
            message=f"Plugin '{m.name}' is healthy.",
            details={"configured_keys": sorted(self._config.keys())},
        )

    @abstractmethod
    def execute(
        self,
        payload: dict[str, Any],
        context: ExecutionContext | None = None,
    ) -> dict[str, Any]:
        """Execute the plugin action with validated input and return structured JSON output."""


class PluginRegistry:
    """Manages plugin discovery, registration, configuration, lifecycle, and guarded execution."""

    def __init__(self) -> None:
        self._plugins: dict[str, Plugin] = {}
        self._states: dict[str, LifecycleState] = {}
        self._discovered_packages: set[str] = set()
        self._executor = concurrent.futures.ThreadPoolExecutor(
            max_workers=8, thread_name_prefix="standly-plugin"
        )

    def register(self, plugin: Plugin) -> Plugin:
        m = plugin.manifest
        self._plugins[m.id] = plugin
        self._states[m.id] = LifecycleState.REGISTERED
        return plugin

    def unregister(self, plugin_id: str) -> None:
        plugin = self._plugins.pop(plugin_id, None)
        if plugin is not None:
            try:
                plugin.shutdown()
            except Exception:
                pass
        self._states.pop(plugin_id, None)

    def discover_package(self, package: ModuleType) -> None:
        pkg_name = package.__name__
        if pkg_name in self._discovered_packages:
            return
        if hasattr(package, "__path__"):
            for module_info in pkgutil.iter_modules(package.__path__):
                if not module_info.name.startswith("_"):
                    importlib.import_module(f"{pkg_name}.{module_info.name}")
        self._discovered_packages.add(pkg_name)

    def discover_builtins(self) -> None:
        from . import builtins as builtins_pkg

        self.discover_package(builtins_pkg)

    def initialize_all(self) -> None:
        for plugin_id, plugin in self._plugins.items():
            try:
                plugin.initialize()
                target = (
                    LifecycleState.ENABLED
                    if plugin.manifest.enabled
                    else LifecycleState.DISABLED
                )
                self._states[plugin_id] = target
            except Exception:
                self._states[plugin_id] = LifecycleState.ERROR

    def shutdown_all(self) -> None:
        for plugin_id, plugin in self._plugins.items():
            try:
                plugin.shutdown()
            finally:
                self._states[plugin_id] = LifecycleState.STOPPED

    def get(self, plugin_id: str) -> Plugin:
        plugin = self._plugins.get(plugin_id)
        if plugin is None:
            raise PluginNotFoundError(f"plugin '{plugin_id}' not found")
        return plugin

    def configure(self, plugin_id: str, config: dict[str, Any]) -> PluginManifest:
        plugin = self.get(plugin_id)
        try:
            plugin.configure(config)
        except SchemaValidationError as exc:
            raise PluginError(f"invalid configuration for plugin '{plugin_id}': {exc}") from exc
        return self._manifest_with_state(plugin)

    def enable(self, plugin_id: str) -> PluginManifest:
        plugin = self.get(plugin_id)
        if self._states.get(plugin_id) in (LifecycleState.REGISTERED, LifecycleState.STOPPED):
            plugin.initialize()
        self._states[plugin_id] = LifecycleState.ENABLED
        return self._manifest_with_state(plugin)

    def disable(self, plugin_id: str) -> PluginManifest:
        plugin = self.get(plugin_id)
        self._states[plugin_id] = LifecycleState.DISABLED
        return self._manifest_with_state(plugin)

    def health_check(self, plugin_id: str) -> ExtensionHealth:
        plugin = self.get(plugin_id)
        state = self._states.get(plugin_id, LifecycleState.REGISTERED)
        if state in (LifecycleState.DISABLED, LifecycleState.STOPPED):
            return ExtensionHealth(
                id=plugin_id,
                ok=False,
                state=state,
                message=f"Plugin '{plugin_id}' is {state.value}.",
            )
        try:
            health = plugin.health_check()
            health.state = state
            return health
        except Exception as exc:
            self._states[plugin_id] = LifecycleState.ERROR
            return ExtensionHealth(
                id=plugin_id,
                ok=False,
                state=LifecycleState.ERROR,
                message=f"Plugin health check failed: {exc}",
            )

    def _manifest_with_state(self, plugin: Plugin) -> PluginManifest:
        m = plugin.manifest
        state = self._states.get(m.id, LifecycleState.REGISTERED)
        return m.model_copy(
            update={
                "enabled": state == LifecycleState.ENABLED,
                "state": state,
                "config": plugin.config,
            }
        )

    def list_manifests(self) -> list[PluginManifest]:
        return [
            self._manifest_with_state(p)
            for p in sorted(self._plugins.values(), key=lambda x: x.manifest.id)
        ]

    def execute(
        self,
        plugin_id: str,
        payload: dict[str, Any],
        context: ExecutionContext | None = None,
    ) -> PluginExecuteResponse:
        plugin = self.get(plugin_id)
        m = self._manifest_with_state(plugin)

        if m.state != LifecycleState.ENABLED:
            raise PluginError(
                f"plugin '{plugin_id}' is not enabled (current state: {m.state.value})"
            )

        if context is not None and context.permissions:
            for perm in m.required_permissions:
                if not context.has_permission(perm):
                    raise PluginPermissionError(
                        f"Caller '{context.actor}' lacks required permission '{perm}' for plugin '{plugin_id}'."
                    )

        # Enforce CLAUDE.md Rule 3.
        try:
            assert_no_performance_scoring(payload)
        except ProductRuleViolation as exc:
            raise PluginError(str(exc)) from exc

        # Validate input schema.
        try:
            validate_json_schema(payload, m.input_schema, path="input")
        except SchemaValidationError as exc:
            raise PluginError(f"input validation failed: {exc}") from exc

        # Enforce CLAUDE.md Rule 5 (HITL approval for consequential plugins).
        if requires_approval_gate(
            requires_human_approval=m.requires_human_approval,
            context=context,
        ):
            proposal = build_approval_proposal(
                extension_type="plugin",
                extension_id=m.id,
                summary=f"Execute consequential plugin '{m.name}'",
                payload=payload,
                required_permission=m.required_permissions[0] if m.required_permissions else "connectors:manage",
            )
            return PluginExecuteResponse(
                plugin_id=m.id,
                version=m.version,
                ok=False,
                output={"status": "pending_approval", "proposal": proposal.model_dump()},
                duration_ms=0.0,
                warnings=["Execution paused pending explicit human approval."],
                approval_required=True,
                approval_proposal=proposal,
            )

        timeout = (
            context.timeout_seconds
            if context is not None and context.timeout_seconds is not None
            else m.timeout_seconds
        )

        started = time.perf_counter()
        future = self._executor.submit(plugin.execute, payload, context)
        try:
            output = future.result(timeout=timeout)
        except concurrent.futures.TimeoutError as exc:
            future.cancel()
            raise PluginTimeoutError(
                f"plugin '{plugin_id}' exceeded timeout of {timeout:.1f}s"
            ) from exc

        duration_ms = round((time.perf_counter() - started) * 1000.0, 2)
        return PluginExecuteResponse(
            plugin_id=m.id,
            version=m.version,
            ok=True,
            output=output,
            duration_ms=duration_ms,
        )


plugin_registry = PluginRegistry()


def register_plugin(cls: type[Plugin]) -> type[Plugin]:
    """Class decorator that instantiates and registers a Plugin automatically on import."""
    plugin_registry.register(cls())
    return cls
