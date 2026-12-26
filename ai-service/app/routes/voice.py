"""Internal Voice API: provider discovery, PII-redacted STT, and TTS with local fallback."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, HTTPException

from ..auth import require_internal_token
from ..services.voice import (
    SynthesizeRequest,
    SynthesizeResponse,
    TranscribeRequest,
    TranscribeResponse,
    voice_service,
)

router = APIRouter(
    prefix="/internal/voice",
    tags=["voice"],
    dependencies=[Depends(require_internal_token)],
)


@router.get("/providers")
def list_voice_providers() -> dict[str, Any]:
    return voice_service.describe_providers()


@router.post("/transcribe", response_model=TranscribeResponse)
async def transcribe_audio(body: TranscribeRequest) -> TranscribeResponse:
    try:
        return await voice_service.transcribe(body)
    except ValueError as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc


@router.post("/synthesize", response_model=SynthesizeResponse)
async def synthesize_speech(body: SynthesizeRequest) -> SynthesizeResponse:
    try:
        return await voice_service.synthesize(body)
    except ValueError as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
