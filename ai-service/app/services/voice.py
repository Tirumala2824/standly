"""Modular Voice Provider abstraction for Standly AI service (STT & TTS).

Supports:
- OpenAiVoiceProvider when OPENAI_API_KEY is configured (Whisper STT + OpenAI TTS).
- LocalFallbackVoiceProvider when external credentials are not configured,
  instructing the frontend to use browser Web Speech API / SpeechSynthesis seamlessly.

All transcripts are PII-redacted via `standly_core.redact_pii` before returning
or logging (CLAUDE.md rule 8).
"""
from __future__ import annotations

import base64
import os
from abc import ABC, abstractmethod
from typing import Any

import httpx
from pydantic import BaseModel, Field
from standly_core import redact_pii


class VoiceProviderInfo(BaseModel):
    id: str
    name: str
    stt_supported: bool
    tts_supported: bool
    configured: bool
    mode: str
    description: str


class TranscribeRequest(BaseModel):
    audio_base64: str | None = None
    mime_type: str = "audio/webm"
    language: str = "en"
    fallback_text: str | None = None


class TranscribeResponse(BaseModel):
    provider: str
    mode: str
    transcript: str
    redacted: bool = True
    fallback_required: bool = False
    message: str | None = None


class SynthesizeRequest(BaseModel):
    text: str = Field(..., min_length=1, max_length=2500)
    voice: str = "alloy"
    speed: float = Field(default=1.0, ge=0.5, le=2.0)
    format: str = "mp3"


class SynthesizeResponse(BaseModel):
    provider: str
    mode: str
    text: str
    audio_base64: str | None = None
    mime_type: str | None = None
    fallback_required: bool = False
    message: str | None = None


class VoiceProvider(ABC):
    """Abstract provider interface so STT/TTS providers can be swapped cleanly."""

    @property
    @abstractmethod
    def info(self) -> VoiceProviderInfo:
        ...

    @abstractmethod
    async def transcribe(self, req: TranscribeRequest) -> TranscribeResponse:
        ...

    @abstractmethod
    async def synthesize(self, req: SynthesizeRequest) -> SynthesizeResponse:
        ...


class LocalFallbackVoiceProvider(VoiceProvider):
    """Zero-credential local fallback provider delegating capture/playback to browser APIs."""

    @property
    def info(self) -> VoiceProviderInfo:
        return VoiceProviderInfo(
            id="browser-local",
            name="Browser Web Speech (Local Fallback)",
            stt_supported=True,
            tts_supported=True,
            configured=True,
            mode="browser_fallback",
            description="Uses browser Web Speech Recognition and SpeechSynthesis with zero external API keys required.",
        )

    async def transcribe(self, req: TranscribeRequest) -> TranscribeResponse:
        cleaned = redact_pii(req.fallback_text or "") or ""
        return TranscribeResponse(
            provider=self.info.id,
            mode="browser_fallback",
            transcript=cleaned,
            redacted=True,
            fallback_required=not bool(cleaned),
            message=(
                "No external STT credentials configured; using browser Web Speech recognition or text input."
                if not cleaned
                else "Transcript PII-redacted via local voice pipeline."
            ),
        )

    async def synthesize(self, req: SynthesizeRequest) -> SynthesizeResponse:
        safe_text = redact_pii(req.text) or ""
        return SynthesizeResponse(
            provider=self.info.id,
            mode="browser_fallback",
            text=safe_text,
            audio_base64=None,
            mime_type=None,
            fallback_required=True,
            message="No external TTS credentials configured; speak via browser SpeechSynthesis.",
        )


class _TranscriptionPayload(BaseModel):
    text: str


class OpenAiVoiceProvider(VoiceProvider):
    """Optional OpenAI Whisper STT + OpenAI TTS provider activated when OPENAI_API_KEY is set."""

    def __init__(
        self,
        api_key: str,
        *,
        stt_model: str = "whisper-1",
        tts_model: str = "tts-1",
        base_url: str = "https://api.openai.com/v1",
    ) -> None:
        self._api_key = api_key
        self._stt_model = stt_model
        self._tts_model = tts_model
        self._base_url = base_url.rstrip("/")

    @property
    def info(self) -> VoiceProviderInfo:
        return VoiceProviderInfo(
            id="openai-voice",
            name="OpenAI Whisper & TTS",
            stt_supported=True,
            tts_supported=True,
            configured=bool(self._api_key),
            mode="server_openai",
            description="Server-side speech-to-text (Whisper) and neural text-to-speech via OpenAI API.",
        )

    async def transcribe(self, req: TranscribeRequest) -> TranscribeResponse:
        if not req.audio_base64:
            cleaned = redact_pii(req.fallback_text or "") or ""
            return TranscribeResponse(
                provider=self.info.id,
                mode="server_openai",
                transcript=cleaned,
                redacted=True,
                fallback_required=not bool(cleaned),
                message="No audio payload provided; returned redacted fallback text.",
            )
        try:
            raw_bytes = base64.b64decode(req.audio_base64, validate=True)
        except Exception as exc:
            raise ValueError(f"Invalid base64 audio payload: {exc}") from exc

        ext = "webm" if "webm" in req.mime_type else "wav"
        headers = {"Authorization": f"Bearer {self._api_key}"}
        files = {"file": (f"standup.{ext}", raw_bytes, req.mime_type)}
        data = {"model": self._stt_model, "language": req.language}
        async with httpx.AsyncClient(timeout=20.0) as client:
            resp = await client.post(
                f"{self._base_url}/audio/transcriptions",
                headers=headers,
                files=files,
                data=data,
            )
            resp.raise_for_status()
            payload = _TranscriptionPayload.model_validate_json(resp.content)
        raw_text = payload.text.strip()
        return TranscribeResponse(
            provider=self.info.id,
            mode="server_openai",
            transcript=redact_pii(raw_text) or "",
            redacted=True,
            fallback_required=False,
        )

    async def synthesize(self, req: SynthesizeRequest) -> SynthesizeResponse:
        safe_text = redact_pii(req.text) or ""
        headers = {
            "Authorization": f"Bearer {self._api_key}",
            "Content-Type": "application/json",
        }
        body = {
            "model": self._tts_model,
            "input": safe_text,
            "voice": req.voice,
            "speed": req.speed,
            "response_format": req.format,
        }
        async with httpx.AsyncClient(timeout=20.0) as client:
            resp = await client.post(
                f"{self._base_url}/audio/speech",
                headers=headers,
                json=body,
            )
            resp.raise_for_status()
            audio_b64 = base64.b64encode(resp.content).decode("ascii")
        mime = "audio/mpeg" if req.format == "mp3" else f"audio/{req.format}"
        return SynthesizeResponse(
            provider=self.info.id,
            mode="server_openai",
            text=safe_text,
            audio_base64=audio_b64,
            mime_type=mime,
            fallback_required=False,
        )


class VoiceService:
    """Selects active VoiceProvider based on environment configuration with clean fallback."""

    def __init__(self) -> None:
        self._fallback = LocalFallbackVoiceProvider()

    def _active_provider(self) -> VoiceProvider:
        preferred = os.getenv("STANDLY_VOICE_PROVIDER", "auto").strip().lower()
        api_key = os.getenv("OPENAI_API_KEY", "").strip()
        if preferred in ("auto", "openai") and api_key:
            return OpenAiVoiceProvider(
                api_key,
                stt_model=os.getenv("OPENAI_STT_MODEL", "whisper-1"),
                tts_model=os.getenv("OPENAI_TTS_MODEL", "tts-1"),
            )
        return self._fallback

    def describe_providers(self) -> dict[str, Any]:
        active = self._active_provider()
        openai_key_set = bool(os.getenv("OPENAI_API_KEY", "").strip())
        providers = [
            self._fallback.info.model_dump(),
            VoiceProviderInfo(
                id="openai-voice",
                name="OpenAI Whisper & TTS",
                stt_supported=True,
                tts_supported=True,
                configured=openai_key_set,
                mode="server_openai" if openai_key_set else "unconfigured",
                description="Optional server-side Whisper STT and neural TTS when OPENAI_API_KEY is configured.",
            ).model_dump(),
        ]
        return {
            "active_provider": active.info.id,
            "active_mode": active.info.mode,
            "server_stt_available": openai_key_set,
            "server_tts_available": openai_key_set,
            "pii_redaction_enabled": True,
            "providers": providers,
        }

    async def transcribe(self, req: TranscribeRequest) -> TranscribeResponse:
        provider = self._active_provider()
        try:
            return await provider.transcribe(req)
        except (httpx.HTTPError, ValueError):
            # Graceful fallback when external provider errors.
            return await self._fallback.transcribe(req)

    async def synthesize(self, req: SynthesizeRequest) -> SynthesizeResponse:
        provider = self._active_provider()
        try:
            return await provider.synthesize(req)
        except (httpx.HTTPError, ValueError):
            return await self._fallback.synthesize(req)


voice_service = VoiceService()
