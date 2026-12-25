import type { TtsOptions, TtsProvider } from "../types";

export type SynthesizeEndpointFn = (payload: {
  text: string;
  speed?: number;
}) => Promise<{
  text: string;
  audio_base64?: string | null;
  mime_type?: string | null;
  fallback_required?: boolean;
}>;

export class ServerApiTtsProvider implements TtsProvider {
  readonly id = "server-api-tts";
  readonly label = "Server TTS (with Browser Fallback)";

  private audio: HTMLAudioElement | null = null;
  private readonly synthesizeFn: SynthesizeEndpointFn;
  private readonly fallback: TtsProvider;

  constructor(synthesizeFn: SynthesizeEndpointFn, fallback: TtsProvider) {
    this.synthesizeFn = synthesizeFn;
    this.fallback = fallback;
  }

  isSupported(): boolean {
    return typeof window !== "undefined" && typeof Audio !== "undefined";
  }

  async speak(text: string, options?: TtsOptions): Promise<void> {
    this.cancel();
    try {
      const res = await this.synthesizeFn({ text, speed: options?.rate ?? 1.0 });
      if (res.audio_base64 && res.mime_type && this.isSupported()) {
        const audio = new Audio(`data:${res.mime_type};base64,${res.audio_base64}`);
        this.audio = audio;
        audio.onplay = () => options?.onStart?.();
        audio.onended = () => {
          this.audio = null;
          options?.onEnd?.();
        };
        audio.onerror = () => {
          this.audio = null;
          void this.fallback.speak(res.text || text, options);
        };
        options?.onStart?.();
        await audio.play();
        return;
      }
      // Clean transparent fallback to browser TTS when server credentials are not configured.
      await this.fallback.speak(res.text || text, options);
    } catch {
      await this.fallback.speak(text, options);
    }
  }

  cancel(): void {
    if (this.audio) {
      try {
        this.audio.pause();
        this.audio.currentTime = 0;
      } catch {
        // Ignore audio element cleanup errors.
      }
      this.audio = null;
    }
    this.fallback.cancel();
  }
}
