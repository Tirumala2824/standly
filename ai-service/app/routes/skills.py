"""Internal Skills API: list, describe, and execute registered AI skills."""
from __future__ import annotations

import logging
import re

from fastapi import APIRouter, Depends, HTTPException

from ..auth import ActorContext, require_internal_token, verify_actor_context
from ..schemas import SkillExecuteRequest, SkillExecuteResponse, SkillMetadata
from ..skills import SkillError, SkillNotFoundError, registry

SKILL_ID_PATTERN = re.compile(r"^[a-z0-9][a-z0-9_-]{0,63}$")

router = APIRouter(
    prefix="/internal/skills",
    tags=["skills"],
    dependencies=[Depends(require_internal_token)],
)


def _validate_skill_id(skill_id: str) -> None:
    if not SKILL_ID_PATTERN.match(skill_id):
        raise HTTPException(
            status_code=422,
            detail="Invalid skill_id: must match ^[a-z0-9][a-z0-9_-]{0,63}$",
        )


def _enforce_skill_permissions(actor: ActorContext | None, required_permissions: list[str]) -> None:
    if actor is None or not required_permissions:
        return
    if not any(perm in actor.permissions for perm in required_permissions):
        raise HTTPException(
            status_code=403,
            detail=f"Actor '{actor.role_id}' lacks required skill permission ({' or '.join(required_permissions)})",
        )


@router.get("", response_model=list[SkillMetadata])
def list_skills(
    _actor: ActorContext | None = Depends(verify_actor_context),
) -> list[SkillMetadata]:
    return registry.list_metadata()


@router.get("/{skill_id}", response_model=SkillMetadata)
def describe_skill(
    skill_id: str,
    _actor: ActorContext | None = Depends(verify_actor_context),
) -> SkillMetadata:
    _validate_skill_id(skill_id)
    try:
        return registry.get(skill_id).metadata
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/execute", response_model=SkillExecuteResponse)
def execute_skill(
    skill_id: str,
    body: SkillExecuteRequest,
    actor: ActorContext | None = Depends(verify_actor_context),
) -> SkillExecuteResponse:
    _validate_skill_id(skill_id)
    try:
        skill = registry.get(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc

    _enforce_skill_permissions(actor, skill.metadata.required_permissions)
    if actor is not None:
        logging.getLogger("standly.ai.skills").info(
            "skill_execute skill_id=%s actor_id=%s role_id=%s team=%s",
            skill_id,
            actor.account_id,
            actor.role_id,
            actor.team,
        )

    try:
        return registry.execute(skill_id, body.input, config=body.config)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except (SkillError, ValueError) as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
