# Standly Modular Voice Architecture

Standly provides a complete interactive voice experience alongside the text experience on `/ask` (Ask Standly), built on modular provider interfaces so STT, TTS, and telephony providers can be swapped independently.

## Architecture Layers

1. **Frontend Voice Package (`packages/standly-voice` / `@standly/voice`)**:
   - `SttProvider` & `TtsProvider` interfaces decouple UI components from concrete speech APIs.
   - **STT Providers**:
     - `BrowserWebSpeechSttProvider`: Browser Web Speech API (`SpeechRecognition` / `webkitSpeechRecognition`) with interim transcripts and error mapping.
     - `ServerApiSttProvider`: `MediaRecorder` audio capture posted to `POST /api/voice/transcribe` (PII-redacted).
   - **TTS Providers**:
     - `BrowserSpeechSynthesisTtsProvider`: `window.speechSynthesis` with rate/pitch/language controls, clean cancellation, and headless safety timer.
     - `ServerApiTtsProvider`: Posts to `POST /api/voice/synthesize`; plays returned audio or transparently falls back to `BrowserSpeechSynthesisTtsProvider` when external credentials are unset.
   - **`VoiceController` State Machine**:
     - Explicit states: `idle`, `connecting`, `listening`, `thinking`, `speaking`, `error`.
     - Microphone permission is requested **only on explicit user action** (never on page load).
     - Supports barge-in / interruption (`Esc` or clicking Interrupt), cancellation, audio level metering, provider mode switching (`auto`, `browser`, `server`), and seamless fallback to text input.
2. **Backend Rust Voice Gateway (`backend-rs/src/voice/` & `backend-rs/src/routes/voice.rs`)**:
   - `GET /api/voice/status` & `GET /api/voice/providers`: Reports interactive STT/TTS providers alongside Bolna telephony status and calling-window configuration.
   - `POST /api/voice/transcribe` & `POST /api/voice/synthesize`: RBAC-protected (`voice:use`), PII-redacted, audited, with graceful browser fallback when `ai-service` or external keys are unavailable.
   - `POST /api/voice/query`: RBAC-scoped cited answers over team memory.
3. **AI Service Voice Providers (`ai-service/app/services/voice.py`)**:
   - `OpenAiVoiceProvider` (Whisper STT + OpenAI TTS) when `OPENAI_API_KEY` is configured.
   - `LocalFallbackVoiceProvider` (zero external credentials required) instructing the client to use browser speech APIs.

## Accessibility & Privacy Guarantees

- **Keyboard navigation**: `Space` (push-to-talk / interrupt), `/` (focus text input), `R` (read brief aloud), `Esc` (stop/cancel).
- **Screen readers**: `aria-live="polite"` status and transcript regions, `role="alert"` on voice errors, and a one-click **Focus text input** fallback button.
- **Consent & PII**: Microphone is active only while listening; all transcripts and synthesized text pass through `redact_pii` before logging or model calls.
