"""Internal Skills API: list, describe, health, enable/disable, and execute registered AI skills."""
from __future__ import annotations

import logging
import re

from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import JSONResponse

from ..auth import ActorContext, require_internal_token, verify_actor_context
from ..schemas import (
    ExtensionHealth,
    SkillExecuteRequest,
    SkillExecuteResponse,
    SkillMetadata,
)
from ..skills import (
    SkillError,
    SkillNotFoundError,
    SkillOutputValidationError,
    SkillPermissionError,
    SkillRegistry,
    SkillTimeoutError,
    SkillValidationError,
    registry,
)

SKILL_ID_PATTERN = re.compile(r"^[a-z0-9][a-z0-9_-]{0,63}$")

router = APIRouter(
    prefix="/internal/skills",
    tags=["skills"],
    dependencies=[Depends(require_internal_token)],
)


def _get_registry(request: Request) -> SkillRegistry:
    return getattr(request.app.state, "skill_registry", registry)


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
async def list_skills(
    _actor: ActorContext | None = Depends(verify_actor_context),  # noqa: B008
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> list[SkillMetadata]:
    return skill_registry.list_metadata()


@router.get("/{skill_id}", response_model=SkillMetadata)
async def describe_skill(
    skill_id: str,
    _actor: ActorContext | None = Depends(verify_actor_context),  # noqa: B008
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> SkillMetadata:
    _validate_skill_id(skill_id)
    try:
        return skill_registry.get_metadata(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.get("/{skill_id}/health", response_model=ExtensionHealth)
async def skill_health(
    skill_id: str,
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> ExtensionHealth:
    _validate_skill_id(skill_id)
    try:
        return await skill_registry.health_check(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/enable", response_model=SkillMetadata)
async def enable_skill(
    skill_id: str,
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> SkillMetadata:
    _validate_skill_id(skill_id)
    try:
        return skill_registry.enable(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/disable", response_model=SkillMetadata)
async def disable_skill(
    skill_id: str,
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> SkillMetadata:
    _validate_skill_id(skill_id)
    try:
        return skill_registry.disable(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/execute", response_model=SkillExecuteResponse)
async def execute_skill(
    skill_id: str,
    body: SkillExecuteRequest,
    actor: ActorContext | None = Depends(verify_actor_context),  # noqa: B008
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> SkillExecuteResponse | JSONResponse:
    _validate_skill_id(skill_id)
    try:
        skill_meta = skill_registry.get_metadata(skill_id)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc

    _enforce_skill_permissions(actor, skill_meta.required_permissions)
    if actor is not None:
        logging.getLogger("standly.ai.skills").info(
            "skill_execute skill_id=%s actor_id=%s role_id=%s team=%s",
            skill_id,
            actor.account_id,
            actor.role_id,
            actor.team,
        )

    try:
        return await skill_registry.execute(
            skill_id,
            body.input,
            config=body.config,
            context=body.context,
        )
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except SkillPermissionError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    except SkillOutputValidationError as exc:
        return JSONResponse(
            status_code=500,
            content={
                "detail": f"skill '{exc.skill_id}' returned malformed output",
                "errors": exc.errors,
            },
        )
    except SkillValidationError as exc:
        return JSONResponse(
            status_code=422,
            content={
                "detail": str(exc),
                "errors": exc.errors,
            },
        )
    except SkillTimeoutError as exc:
        raise HTTPException(status_code=504, detail=str(exc)) from exc
    except (SkillError, ValueError) as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
