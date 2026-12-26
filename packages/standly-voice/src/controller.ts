import { BrowserWebSpeechSttProvider } from "./providers/browserStt";
import { BrowserSpeechSynthesisTtsProvider } from "./providers/browserTts";
import type {
  SttProvider,
  TtsProvider,
  VoiceControllerOptions,
  VoiceError,
  VoiceProviderMode,
  VoiceSnapshot,
  VoiceState,
} from "./types";

type Listener = () => void;

export class VoiceController {
  private readonly browserStt: SttProvider;
  private readonly serverStt?: SttProvider;
  private readonly browserTts: TtsProvider;
  private readonly serverTts?: TtsProvider;
  private readonly lang: string;
  private readonly requestMicMeter?: () => Promise<{ stop: () => void }>;
  private onFinalTranscript: (transcript: string) => void;

  private listeners = new Set<Listener>();
  private levelListeners = new Set<Listener>();
  private stopMeterFn: (() => void) | null = null;
  private activeStt: SttProvider;
  private activeTts: TtsProvider;
  private level: number;
  private speechSeq = 0;
  private snapshot: VoiceSnapshot;

  constructor(options: VoiceControllerOptions) {
    this.browserStt = options.browserStt ?? new BrowserWebSpeechSttProvider();
    this.serverStt = options.serverStt;
    this.browserTts = options.browserTts ?? new BrowserSpeechSynthesisTtsProvider();
    this.serverTts = options.serverTts;
    this.lang = options.lang ?? "en-IN";
    this.requestMicMeter = options.requestMicMeter;
    this.onFinalTranscript = options.onFinalTranscript;

    const mode = options.initialProviderMode ?? "auto";
    this.activeStt = this.resolveStt(mode);
    this.activeTts = this.resolveTts(mode);
    const initialState = options.initialState ?? "idle";
    this.level = initialState === "listening" ? 0.58 : 0;

    this.snapshot = {
      state: initialState,
      providerMode: mode,
      activeSttId: this.activeStt.id,
      activeTtsId: this.activeTts.id,
      recognitionSupported: this.browserStt.isSupported() || Boolean(this.serverStt?.isSupported()),
      synthesisSupported: this.browserTts.isSupported() || Boolean(this.serverTts?.isSupported()),
      micDenied: false,
      notice: null,
      error: null,
      interimTranscript: "",
      level: this.level,
    };
  }

  private resolveStt(mode: VoiceProviderMode): SttProvider {
    if (mode === "server" && this.serverStt?.isSupported()) {
      return this.serverStt;
    }
    if (mode === "browser" || this.browserStt.isSupported()) {
      return this.browserStt;
    }
    if (this.serverStt?.isSupported()) {
      return this.serverStt;
    }
    return this.browserStt;
  }

  private resolveTts(mode: VoiceProviderMode): TtsProvider {
    if (mode === "server" && this.serverTts) {
      return this.serverTts;
    }
    if (mode === "auto" && this.serverTts) {
      return this.serverTts;
    }
    return this.browserTts;
  }

  subscribe = (listener: Listener): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): VoiceSnapshot => this.snapshot;

  subscribeLevel = (listener: Listener): (() => void) => {
    this.levelListeners.add(listener);
    return () => {
      this.levelListeners.delete(listener);
    };
  };

  getLevel = (): number => this.level;

  private update(patch: Partial<VoiceSnapshot>): void {
    this.snapshot = { ...this.snapshot, ...patch };
    for (const l of this.listeners) {
      l();
    }
  }

  setOnFinalTranscript(fn: (transcript: string) => void): void {
    this.onFinalTranscript = fn;
  }

  setState(state: VoiceState): void {
    this.update({ state });
  }

  setLevel(level: number): void {
    const clamped = Math.max(0, Math.min(1, level));
    if (this.level === clamped) return;
    this.level = clamped;
    for (const l of this.levelListeners) {
      l();
    }
  }

  setProviderMode(mode: VoiceProviderMode): void {
    this.interrupt();
    this.activeStt = this.resolveStt(mode);
    this.activeTts = this.resolveTts(mode);
    this.update({
      providerMode: mode,
      activeSttId: this.activeStt.id,
      activeTtsId: this.activeTts.id,
      notice: null,
      error: null,
    });
  }

  clearNotice(): void {
    this.update({ notice: null, error: null });
  }

  private stopMeter(): void {
    if (this.stopMeterFn) {
      try {
        this.stopMeterFn();
      } catch {
        // Ignore meter cleanup errors.
      }
      this.stopMeterFn = null;
    }
    this.setLevel(0);
  }

  interrupt(): void {
    this.speechSeq += 1;
    this.activeTts.cancel();
    this.activeStt.abort();
    this.stopMeter();
    this.update({
      state: "idle",
      interimTranscript: "",
    });
  }

  stopListening(): void {
    if (this.snapshot.state === "connecting") {
      this.interrupt();
      return;
    }
    this.activeStt.stop();
    this.stopMeter();
  }

  async startListening(): Promise<void> {
    const seq = ++this.speechSeq;
    this.activeTts.cancel();
    this.update({
      state: "connecting",
      notice: null,
      error: null,
      interimTranscript: "",
    });

    this.activeStt = this.resolveStt(this.snapshot.providerMode);

    if (!this.activeStt.isSupported()) {
      const err: VoiceError = {
        code: "stt_unsupported",
        message: "Speech recognition isn't supported in this browser. Type your question below.",
        recoverable: false,
      };
      this.update({
        state: "error",
        error: err,
        notice: err.message,
      });
      return;
    }

    if (this.requestMicMeter) {
      try {
        const meter = await this.requestMicMeter();
        if (seq !== this.speechSeq) {
          meter.stop();
          return;
        }
        this.stopMeterFn = meter.stop;
        this.update({ micDenied: false });
      } catch (err) {
        if (seq !== this.speechSeq) return;
        const name = err instanceof Error ? err.name : "";
        const denied =
          name === "NotAllowedError" ||
          name === "PermissionDeniedError" ||
          name === "SecurityError";
        const voiceErr: VoiceError = denied
          ? {
              code: "mic_denied",
              message: "Microphone permission denied. Type your question below — everything still works.",
              recoverable: false,
            }
          : {
              code: "mic_unavailable",
              message: "No microphone available. Type your question below — everything still works.",
              recoverable: true,
            };
        this.stopMeter();
        this.update({
          state: "error",
          micDenied: denied,
          error: voiceErr,
          notice: voiceErr.message,
        });
        return;
      }
    }

    let receivedFinal = false;
    await this.activeStt.start(
      {
        onInterim: (transcript) => {
          if (seq !== this.speechSeq) return;
          this.update({ interimTranscript: transcript });
        },
        onFinal: (transcript) => {
          if (seq !== this.speechSeq) return;
          receivedFinal = true;
          this.stopMeter();
          this.update({ interimTranscript: "" });
          this.onFinalTranscript(transcript);
        },
        onError: (err) => {
          if (seq !== this.speechSeq) return;
          this.stopMeter();
          this.update({
            state: err.code === "no_speech" ? "idle" : "error",
            micDenied: err.code === "mic_denied" ? true : this.snapshot.micDenied,
            error: err,
            notice: err.message,
            interimTranscript: "",
          });
        },
        onEnd: () => {
          if (seq !== this.speechSeq) return;
          this.stopMeter();
          if (!receivedFinal && (this.snapshot.state === "listening" || this.snapshot.state === "connecting")) {
            this.update({ state: "idle", interimTranscript: "" });
          }
        },
      },
      { lang: this.lang },
    );
    if (seq === this.speechSeq && this.snapshot.state === "connecting" && !receivedFinal) {
      this.update({ state: "listening", activeSttId: this.activeStt.id });
    }
  }

  async toggleListening(): Promise<void> {
    if (this.snapshot.state === "speaking") {
      this.interrupt();
      return;
    }
    if (this.snapshot.state === "listening" || this.snapshot.state === "connecting") {
      this.stopListening();
      return;
    }
    if (this.snapshot.state === "thinking") {
      return;
    }
    await this.startListening();
  }

  speak(text: string, onDone?: () => void): void {
    this.speechSeq += 1;
    const seq = this.speechSeq;
    this.activeTts.cancel();
    this.activeStt.abort();
    this.stopMeter();
    this.activeTts = this.resolveTts(this.snapshot.providerMode);
    this.update({
      activeTtsId: this.activeTts.id,
      notice: null,
      error: null,
    });
    void this.activeTts.speak(text, {
      lang: this.lang,
      onStart: () => {
        if (this.speechSeq !== seq) return;
        this.update({ state: "speaking" });
      },
      onEnd: () => {
        if (this.speechSeq !== seq) return;
        if (this.snapshot.state === "speaking") {
          this.update({ state: "idle" });
        }
        onDone?.();
      },
      onError: (err) => {
        if (this.speechSeq !== seq) return;
        this.update({ state: "error", error: err, notice: err.message });
        onDone?.();
      },
    });
  }

  dispose(): void {
    this.interrupt();
    this.listeners.clear();
    this.levelListeners.clear();
  }
}
