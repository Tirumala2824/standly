import type { SttCallbacks, SttProvider } from "../types";

export type TranscribeEndpointFn = (payload: {
  audio_base64: string;
  mime_type: string;
  language: string;
}) => Promise<{
  transcript: string;
  fallback_required?: boolean;
  message?: string | null;
}>;

function blobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onloadend = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const idx = result.indexOf(",");
      resolve(idx >= 0 ? result.slice(idx + 1) : result);
    };
    reader.onerror = () => reject(new Error("Could not encode audio recording"));
    reader.readAsDataURL(blob);
  });
}

export class ServerApiSttProvider implements SttProvider {
  readonly id = "server-api-stt";
  readonly label = "Server STT (PII-Redacted)";

  private recorder: MediaRecorder | null = null;
  private stream: MediaStream | null = null;
  private chunks: Blob[] = [];
  private sequence = 0;
  private readonly transcribeFn: TranscribeEndpointFn;

  constructor(transcribeFn: TranscribeEndpointFn) {
    this.transcribeFn = transcribeFn;
  }

  isSupported(): boolean {
    return (
      typeof window !== "undefined" &&
      typeof MediaRecorder !== "undefined" &&
      typeof navigator !== "undefined" &&
      Boolean(navigator.mediaDevices?.getUserMedia)
    );
  }

  async start(callbacks: SttCallbacks, options?: { lang?: string }): Promise<void> {
    if (!this.isSupported()) {
      callbacks.onError({
        code: "stt_unsupported",
        message: "Audio recording isn't supported in this browser. Type your question below.",
        recoverable: false,
      });
      return;
    }

    const seq = ++this.sequence;
    this.chunks = [];
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      if (seq !== this.sequence) {
        stream.getTracks().forEach((track) => track.stop());
        return;
      }
      this.stream = stream;
      const mimeType = MediaRecorder.isTypeSupported("audio/webm") ? "audio/webm" : "";
      const recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);
      this.recorder = recorder;

      recorder.ondataavailable = (ev) => {
        if (seq === this.sequence && ev.data && ev.data.size > 0) {
          this.chunks.push(ev.data);
        }
      };

      recorder.onstop = () => {
        if (seq !== this.sequence) return;
        const recorded = this.chunks;
        const mime = recorder.mimeType || "audio/webm";
        this.cleanupStream();
        if (recorded.length === 0) {
          callbacks.onEnd();
          return;
        }
        void (async () => {
          try {
            callbacks.onInterim("Transcribing audio (PII-redacted)…");
            const blob = new Blob(recorded, { type: mime });
            const audio_base64 = await blobToBase64(blob);
            if (seq !== this.sequence) return;
            const res = await this.transcribeFn({
              audio_base64,
              mime_type: mime,
              language: (options?.lang ?? "en").split("-")[0],
            });
            if (seq !== this.sequence) return;
            if (res.transcript && res.transcript.trim()) {
              callbacks.onFinal(res.transcript.trim());
            } else {
              callbacks.onError({
                code: "no_speech",
                message:
                  res.message ||
                  "Server STT is not configured with external keys. Switch to Browser voice or type below.",
                recoverable: true,
              });
            }
          } catch {
            if (seq !== this.sequence) return;
            callbacks.onError({
              code: "network",
              message: "Could not transcribe audio via server. Switch to Browser voice or type below.",
              recoverable: true,
            });
          } finally {
            if (seq === this.sequence) callbacks.onEnd();
          }
        })();
      };

      recorder.start();
    } catch (err) {
      if (seq !== this.sequence) return;
      this.cleanupStream();
      const name = err instanceof Error ? err.name : "";
      if (name === "NotAllowedError" || name === "PermissionDeniedError" || name === "SecurityError") {
        callbacks.onError({
          code: "mic_denied",
          message: "Microphone permission denied. Type your question below — everything still works.",
          recoverable: false,
        });
      } else {
        callbacks.onError({
          code: "mic_unavailable",
          message: "No microphone available. Type your question below — everything still works.",
          recoverable: false,
        });
      }
    }
  }

  stop(): void {
    if (this.recorder && this.recorder.state !== "inactive") {
      try {
        this.recorder.stop();
      } catch {
        this.cleanupStream();
      }
    }
  }

  abort(): void {
    this.sequence += 1;
    this.stop();
    this.cleanupStream();
  }

  private cleanupStream(): void {
    if (this.stream) {
      this.stream.getTracks().forEach((t) => t.stop());
      this.stream = null;
    }
    this.recorder = null;
    this.chunks = [];
  }
}
