"""Internal Skills API: list, describe, and execute registered AI skills."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import JSONResponse

from ..auth import require_internal_token
from ..schemas import SkillExecuteRequest, SkillExecuteResponse, SkillMetadata
from ..skills import (
    SkillError,
    SkillNotFoundError,
    SkillOutputValidationError,
    SkillRegistry,
    SkillTimeoutError,
    SkillValidationError,
    registry,
)

router = APIRouter(
    prefix="/internal/skills",
    tags=["skills"],
    dependencies=[Depends(require_internal_token)],
)


def _get_registry(request: Request) -> SkillRegistry:
    return getattr(request.app.state, "skill_registry", registry)


@router.get("", response_model=list[SkillMetadata])
def list_skills(skill_registry: SkillRegistry = Depends(_get_registry)) -> list[SkillMetadata]:
    return skill_registry.list_metadata()


@router.get("/{skill_id}", response_model=SkillMetadata)
def describe_skill(
    skill_id: str,
    skill_registry: SkillRegistry = Depends(_get_registry),
) -> SkillMetadata:
    try:
        return skill_registry.get(skill_id).metadata
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc


@router.post("/{skill_id}/execute", response_model=SkillExecuteResponse)
async def execute_skill(
    skill_id: str,
    body: SkillExecuteRequest,
    skill_registry: SkillRegistry = Depends(_get_registry),
) -> SkillExecuteResponse | JSONResponse:
    try:
        return await skill_registry.execute(skill_id, body.input, config=body.config)
    except SkillNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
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
