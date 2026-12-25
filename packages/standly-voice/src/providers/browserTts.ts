import type { TtsOptions, TtsProvider } from "../types";

export class BrowserSpeechSynthesisTtsProvider implements TtsProvider {
  readonly id = "browser-speech-synthesis";
  readonly label = "Browser Speech Synthesis";

  private timer: ReturnType<typeof setTimeout> | null = null;

  isSupported(): boolean {
    return typeof window !== "undefined" && "speechSynthesis" in window;
  }

  async speak(text: string, options?: TtsOptions): Promise<void> {
    this.cancel();
    if (!this.isSupported()) {
      options?.onStart?.();
      this.timer = setTimeout(() => {
        this.timer = null;
        options?.onEnd?.();
      }, 1600);
      return;
    }

    const utterance = new SpeechSynthesisUtterance(text);
    utterance.rate = options?.rate ?? 1.02;
    utterance.pitch = options?.pitch ?? 1.0;
    if (options?.lang) {
      utterance.lang = options.lang;
    }

    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      if (this.timer !== null) {
        clearTimeout(this.timer);
        this.timer = null;
      }
      options?.onEnd?.();
    };

    utterance.onstart = () => options?.onStart?.();
    utterance.onend = finish;
    utterance.onerror = finish;

    options?.onStart?.();
    try {
      window.speechSynthesis.speak(utterance);
      // Safety fallback for headless / muted browsers that never fire onend.
      const maxMs = Math.min(14000, Math.max(2600, text.length * 85));
      this.timer = setTimeout(finish, maxMs);
    } catch {
      finish();
    }
  }

  cancel(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    if (this.isSupported()) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // Ignore browser quirks when nothing is speaking.
      }
    }
  }
}
