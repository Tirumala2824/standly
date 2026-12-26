"""Internal Skills API: list, describe, health, enable/disable, and execute registered AI skills."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException

from ..auth import require_internal_token
from ..schemas import (
    ExtensionHealth,
    SkillExecuteRequest,
    SkillExecuteResponse,
    SkillMetadata,
)
from ..skills import (
    SkillError,
    SkillNotFoundError,
    SkillPermissionError,
    SkillTimeoutError,
    registry,
)

router = APIRouter(
    prefix="/internal/skills",
    tags=["skills"],
    dependencies=[Depends(require_internal_token)],
)


@router.get("", response_model=list[SkillMetadata])
def list_skills() -> list[SkillMetadata]:
    return registry.list_metadata()


@router.get("/{skill_id}", response_model=SkillMetadata)
def describe_skill(skill_id: str) -> SkillMetadata:
    try:
        registry.get(skill_id)
        for m in registry.list_metadata():
            if m.id == skill_id:
                return m
        raise SkillNotFoundError(f"skill '{skill_id}' not found")
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.get("/{skill_id}/health", response_model=ExtensionHealth)
def skill_health(skill_id: str) -> ExtensionHealth:
    try:
        return registry.health_check(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/enable", response_model=SkillMetadata)
def enable_skill(skill_id: str) -> SkillMetadata:
    try:
        return registry.enable(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/disable", response_model=SkillMetadata)
def disable_skill(skill_id: str) -> SkillMetadata:
    try:
        return registry.disable(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/execute", response_model=SkillExecuteResponse)
def execute_skill(skill_id: str, body: SkillExecuteRequest) -> SkillExecuteResponse:
    try:
        return registry.execute(
            skill_id,
            body.input,
            config=body.config,
            context=body.context,
        )
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except SkillPermissionError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    except SkillTimeoutError as exc:
        raise HTTPException(status_code=504, detail=str(exc)) from exc
    except (SkillError, ValueError) as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
