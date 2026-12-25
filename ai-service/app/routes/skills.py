"""Internal Skills API: list, describe, and execute registered AI skills."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException

from ..auth import require_internal_token
from ..schemas import SkillExecuteRequest, SkillExecuteResponse, SkillMetadata
from ..skills import SkillError, SkillNotFoundError, registry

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
        return registry.get(skill_id).metadata
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/execute", response_model=SkillExecuteResponse)
def execute_skill(skill_id: str, body: SkillExecuteRequest) -> SkillExecuteResponse:
    try:
        return registry.execute(skill_id, body.input, config=body.config)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except (SkillError, ValueError) as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
