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
