import type { SttCallbacks, SttProvider } from "../types";

type SpeechRecognitionEventLike = {
  resultIndex: number;
  results: ArrayLike<{
    isFinal: boolean;
    0: { transcript: string };
  }>;
};

type SpeechRecognitionErrorLike = {
  error: string;
  message?: string;
};

type SpeechRecognitionLike = {
  lang: string;
  interimResults: boolean;
  continuous: boolean;
  onresult: ((ev: SpeechRecognitionEventLike) => void) | null;
  onerror: ((ev: SpeechRecognitionErrorLike) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
  abort: () => void;
};

type SpeechRecognitionCtor = new () => SpeechRecognitionLike;

function getRecognitionCtor(): SpeechRecognitionCtor | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as {
    SpeechRecognition?: SpeechRecognitionCtor;
    webkitSpeechRecognition?: SpeechRecognitionCtor;
  };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

export class BrowserWebSpeechSttProvider implements SttProvider {
  readonly id = "browser-web-speech";
  readonly label = "Browser Web Speech";

  private rec: SpeechRecognitionLike | null = null;
  private finalBuffer = "";

  isSupported(): boolean {
    return getRecognitionCtor() !== null;
  }

  async start(callbacks: SttCallbacks, options?: { lang?: string }): Promise<void> {
    const Ctor = getRecognitionCtor();
    if (!Ctor) {
      callbacks.onError({
        code: "stt_unsupported",
        message: "Speech recognition isn't supported in this browser. Type your question below.",
        recoverable: false,
      });
      return;
    }

    this.finalBuffer = "";
    const rec = new Ctor();
    rec.lang = options?.lang ?? "en-IN";
    rec.interimResults = true;
    rec.continuous = false;

    rec.onresult = (ev) => {
      let interim = "";
      let finals = this.finalBuffer;
      for (let i = ev.resultIndex; i < ev.results.length; i++) {
        const chunk = ev.results[i][0].transcript;
        if (ev.results[i].isFinal) {
          finals += `${chunk} `;
        } else {
          interim += chunk;
        }
      }
      this.finalBuffer = finals;
      callbacks.onInterim((finals + interim).trim());
    };

    rec.onerror = (ev) => {
      this.rec = null;
      if (ev.error === "not-allowed" || ev.error === "service-not-allowed") {
        callbacks.onError({
          code: "mic_denied",
          message: "Microphone access blocked. Use the text input below instead.",
          recoverable: false,
        });
      } else if (ev.error === "no-speech") {
        callbacks.onError({
          code: "no_speech",
          message: "Didn't catch anything. Use Push to talk to try again, or type below.",
          recoverable: true,
        });
      } else if (ev.error !== "aborted") {
        callbacks.onError({
          code: "provider_error",
          message: `Voice input stopped (${ev.error}). You can type below.`,
          recoverable: true,
        });
      }
    };

    rec.onend = () => {
      this.rec = null;
      const captured = this.finalBuffer.trim();
      this.finalBuffer = "";
      if (captured) {
        callbacks.onFinal(captured);
      }
      callbacks.onEnd();
    };

    this.rec = rec;
    try {
      rec.start();
    } catch {
      this.rec = null;
      callbacks.onError({
        code: "provider_error",
        message: "Could not start voice capture. Type your question below.",
        recoverable: true,
      });
    }
  }

  stop(): void {
    try {
      this.rec?.stop();
    } catch {
      // Ignore stop errors if already ended.
    }
  }

  abort(): void {
    try {
      this.rec?.abort();
    } catch {
      // Ignore abort errors on inactive instance.
    }
    this.rec = null;
    this.finalBuffer = "";
  }
}
