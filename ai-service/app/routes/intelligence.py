"""Direct internal intelligence endpoints called by the Rust primary API."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import JSONResponse

from ..auth import require_internal_token
from ..config import load_settings
from ..schemas import ExtractRequest, ExtractResponse, RedactRequest, RedactResponse
from ..services import privacy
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
    prefix="/internal/intelligence",
    tags=["intelligence"],
    dependencies=[Depends(require_internal_token)],
)


def _get_registry(request: Request) -> SkillRegistry:
    return getattr(request.app.state, "skill_registry", registry)


@router.post("/redact", response_model=RedactResponse)
def redact_text(body: RedactRequest) -> RedactResponse:
    return RedactResponse(redacted=privacy.redact(body.text) or "")


@router.post("/extract", response_model=ExtractResponse)
async def extract_standup(
    body: ExtractRequest,
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> ExtractResponse | JSONResponse:
    settings = load_settings()
    payload: dict[str, Any] = {
        "transcript": body.transcript,
        "employee_name": body.employee_name,
        "known_names": body.known_names,
        "roster": {str(k): v for k, v in body.roster.items()} if body.roster is not None else None,
        "aliases": [list(a) for a in body.aliases] if body.aliases is not None else None,
        "extracted_data": privacy.redact_extracted_data(body.extracted_data),
        "today": body.today,
    }
    try:
        res = await skill_registry.execute(
            "standup-extraction",
            payload,
            config={"bolna_extraction_category": settings.bolna_extraction_category},
        )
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

    return ExtractResponse.model_validate(res.output)
