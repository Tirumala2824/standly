"""Internal Plugins API: discovery, config validation, lifecycle, health, and HITL-guarded execution."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException
from standly_extensions import (
    PluginError,
    PluginNotFoundError,
    PluginPermissionError,
    PluginTimeoutError,
    plugin_registry,
)

from ..auth import require_internal_token
from ..schemas import (
    ExtensionHealth,
    PluginConfigureRequest,
    PluginExecuteRequest,
    PluginExecuteResponse,
    PluginManifest,
)

router = APIRouter(
    prefix="/internal/plugins",
    tags=["plugins"],
    dependencies=[Depends(require_internal_token)],
)


@router.get("", response_model=list[PluginManifest])
def list_plugins() -> list[PluginManifest]:
    plugin_registry.discover_builtins()
    return plugin_registry.list_manifests()


@router.get("/{plugin_id}", response_model=PluginManifest)
def describe_plugin(plugin_id: str) -> PluginManifest:
    plugin_registry.discover_builtins()
    try:
        plugin_registry.get(plugin_id)
        for m in plugin_registry.list_manifests():
            if m.id == plugin_id:
                return m
        raise PluginNotFoundError(f"plugin '{plugin_id}' not found")
    except PluginNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.get("/{plugin_id}/health", response_model=ExtensionHealth)
def plugin_health(plugin_id: str) -> ExtensionHealth:
    plugin_registry.discover_builtins()
    try:
        return plugin_registry.health_check(plugin_id)
    except PluginNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{plugin_id}/configure", response_model=PluginManifest)
def configure_plugin(plugin_id: str, body: PluginConfigureRequest) -> PluginManifest:
    plugin_registry.discover_builtins()
    try:
        return plugin_registry.configure(plugin_id, body.config)
    except PluginNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except PluginError as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc


@router.post("/{plugin_id}/enable", response_model=PluginManifest)
def enable_plugin(plugin_id: str) -> PluginManifest:
    plugin_registry.discover_builtins()
    try:
        return plugin_registry.enable(plugin_id)
    except PluginNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{plugin_id}/disable", response_model=PluginManifest)
def disable_plugin(plugin_id: str) -> PluginManifest:
    plugin_registry.discover_builtins()
    try:
        return plugin_registry.disable(plugin_id)
    except PluginNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{plugin_id}/execute", response_model=PluginExecuteResponse)
def execute_plugin(plugin_id: str, body: PluginExecuteRequest) -> PluginExecuteResponse:
    plugin_registry.discover_builtins()
    try:
        return plugin_registry.execute(plugin_id, body.input, context=body.context)
    except PluginNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except PluginPermissionError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    except PluginTimeoutError as exc:
        raise HTTPException(status_code=504, detail=str(exc)) from exc
    except (PluginError, ValueError) as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
