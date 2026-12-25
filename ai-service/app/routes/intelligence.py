"""Direct internal intelligence endpoints called by the Rust primary API."""
from __future__ import annotations

from fastapi import APIRouter, Depends

from ..auth import require_internal_token
from ..config import load_settings
from ..schemas import ExtractRequest, ExtractResponse, RedactRequest, RedactResponse
from ..services import extraction, privacy

router = APIRouter(
    prefix="/internal/intelligence",
    tags=["intelligence"],
    dependencies=[Depends(require_internal_token)],
)


@router.post("/redact", response_model=RedactResponse)
def redact_text(body: RedactRequest) -> RedactResponse:
    return RedactResponse(redacted=privacy.redact(body.text) or "")


@router.post("/extract", response_model=ExtractResponse)
def extract_standup(body: ExtractRequest) -> ExtractResponse:
    settings = load_settings()
    redacted = privacy.redact(body.transcript) or ""
    structured = extraction.from_bolna(body.extracted_data, category=settings.bolna_extraction_category)
    ext, method = extraction.extract_update(
        redacted,
        body.employee_name,
        body.known_names,
        structured=structured,
        roster=body.roster,
        aliases=body.aliases,
        today=body.today,
    )
    return ExtractResponse(update=ext, method=method, redacted_transcript=redacted)
