"use client";

export type VoiceState =
  | "idle"
  | "connecting"
  | "listening"
  | "thinking"
  | "speaking"
  | "cancelled"
  | "error";

export type VoiceProviderMode = "auto" | "browser" | "server";

export type VoiceErrorCode =
  | "mic_denied"
  | "mic_unavailable"
  | "stt_unsupported"
  | "no_speech"
  | "network"
  | "provider_error";

export type VoiceError = {
  code: VoiceErrorCode;
  message: string;
  recoverable: boolean;
};

export type SttCallbacks = {
  onInterim: (transcript: string) => void;
  onFinal: (transcript: string) => void;
  onError: (err: VoiceError) => void;
  onEnd: () => void;
};

export interface SttProvider {
  readonly id: string;
  readonly label: string;
  isSupported(): boolean;
  start(callbacks: SttCallbacks, options?: { lang?: string }): Promise<void>;
  stop(): void;
  abort(): void;
}

export type TtsOptions = {
  lang?: string;
  rate?: number;
  pitch?: number;
  onStart?: () => void;
  onEnd?: () => void;
  onError?: (err: VoiceError) => void;
};

export interface TtsProvider {
  readonly id: string;
  readonly label: string;
  isSupported(): boolean;
  speak(text: string, options?: TtsOptions): Promise<void>;
  cancel(): void;
}

export type VoiceSnapshot = {
  state: VoiceState;
  providerMode: VoiceProviderMode;
  activeSttId: string;
  activeTtsId: string;
  recognitionSupported: boolean;
  synthesisSupported: boolean;
  micDenied: boolean;
  notice: string | null;
  error: VoiceError | null;
  interimTranscript: string;
  level: number;
};

export type VoiceControllerOptions = {
  initialState?: VoiceState;
  initialProviderMode?: VoiceProviderMode;
  lang?: string;
  browserStt?: SttProvider;
  serverStt?: SttProvider;
  browserTts?: TtsProvider;
  serverTts?: TtsProvider;
  onFinalTranscript: (transcript: string) => void;
  requestMicMeter?: () => Promise<{ stop: () => void }>;
};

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

export class BrowserSpeechSynthesisTtsProvider implements TtsProvider {
  readonly id = "browser-speech-synthesis";
  readonly label = "Browser Speech Synthesis";

  private timer: ReturnType<typeof setTimeout> | null = null;
  private speechSeq = 0;

  isSupported(): boolean {
    return typeof window !== "undefined" && "speechSynthesis" in window;
  }

  async speak(text: string, options?: TtsOptions): Promise<void> {
    this.cancel();
    const seq = this.speechSeq;
    if (!this.isSupported()) {
      options?.onStart?.();
      this.timer = globalThis.setTimeout(() => {
        this.timer = null;
        if (this.speechSeq !== seq) return;
        options?.onEnd?.();
      }, 1800);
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
        globalThis.clearTimeout(this.timer);
        this.timer = null;
      }
      if (this.speechSeq !== seq) return;
      options?.onEnd?.();
    };

    utterance.onstart = () => {
      if (this.speechSeq === seq) {
        options?.onStart?.();
      }
    };
    utterance.onend = finish;
    utterance.onerror = finish;

    options?.onStart?.();
    try {
      window.speechSynthesis.speak(utterance);
      const maxMs = Math.min(14000, Math.max(2600, text.length * 85));
      this.timer = globalThis.setTimeout(finish, maxMs);
    } catch {
      finish();
    }
  }

  cancel(): void {
    this.speechSeq += 1;
    if (this.timer !== null) {
      globalThis.clearTimeout(this.timer);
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
  private speechSeq = 0;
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
    const seq = this.speechSeq;
    try {
      const res = await this.synthesizeFn({ text, speed: options?.rate ?? 1.0 });
      if (this.speechSeq !== seq) return;
      if (res.audio_base64 && res.mime_type && this.isSupported()) {
        const audio = new Audio(`data:${res.mime_type};base64,${res.audio_base64}`);
        this.audio = audio;
        audio.onplay = () => {
          if (this.speechSeq === seq) options?.onStart?.();
        };
        audio.onended = () => {
          if (this.audio === audio) this.audio = null;
          if (this.speechSeq === seq) options?.onEnd?.();
        };
        audio.onerror = () => {
          if (this.audio === audio) this.audio = null;
          if (this.speechSeq === seq) {
            void this.fallback.speak(res.text || text, options);
          }
        };
        options?.onStart?.();
        await audio.play();
        return;
      }
      await this.fallback.speak(res.text || text, options);
    } catch {
      if (this.speechSeq !== seq) return;
      await this.fallback.speak(text, options);
    }
  }

  cancel(): void {
    this.speechSeq += 1;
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
