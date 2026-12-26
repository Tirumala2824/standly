"use client";

import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import type { AgentState } from "./types";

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

export type VoiceRecognitionCallbacks = {
  onInterim: (transcript: string) => void;
  onFinal: (transcript: string) => void;
  onError: (error: string, message?: string) => void;
  onEnd: () => void;
};

export type VoiceRecognitionSession = {
  stop: () => void;
  abort: () => void;
};

export type VoiceSpeakOptions = {
  locale?: string;
  rate?: number;
  pitch?: number;
  onStart?: () => void;
  onEnd?: () => void;
};

export interface VoiceSpeechAdapter {
  readonly name: string;
  isRecognitionSupported(): boolean;
  isSynthesisSupported(): boolean;
  startRecognition(
    options: { locale: string },
    callbacks: VoiceRecognitionCallbacks
  ): VoiceRecognitionSession | null;
  speak(text: string, options?: VoiceSpeakOptions): void;
  cancelSpeech(): void;
}

export function resolveSpeechLocale(explicitLocale?: string): string {
  const trimmed = explicitLocale?.trim();
  if (trimmed) return trimmed;
  if (typeof navigator !== "undefined" && navigator.language?.trim()) {
    return navigator.language.trim();
  }
  return "en-US";
}

export class WebSpeechAdapter implements VoiceSpeechAdapter {
  readonly name = "web-speech";
  private speechTimer: ReturnType<typeof setTimeout> | null = null;
  private speechSeq = 0;

  private clearSpeechTimer(): void {
    if (this.speechTimer !== null) {
      globalThis.clearTimeout(this.speechTimer);
      this.speechTimer = null;
    }
  }

  isRecognitionSupported(): boolean {
    return getRecognitionCtor() !== null;
  }

  isSynthesisSupported(): boolean {
    return typeof window !== "undefined" && "speechSynthesis" in window;
  }

  startRecognition(
    options: { locale: string },
    callbacks: VoiceRecognitionCallbacks
  ): VoiceRecognitionSession | null {
    const Ctor = getRecognitionCtor();
    if (!Ctor) return null;

    const rec = new Ctor();
    rec.lang = resolveSpeechLocale(options.locale);
    rec.interimResults = true;
    rec.continuous = false;

    let finalBuffer = "";
    let ended = false;

    rec.onresult = (ev) => {
      let interim = "";
      for (let i = ev.resultIndex; i < ev.results.length; i++) {
        const chunk = ev.results[i][0].transcript;
        if (ev.results[i].isFinal) {
          finalBuffer += chunk + " ";
        } else {
          interim += chunk;
        }
      }
      callbacks.onInterim((finalBuffer + interim).trim());
    };

    rec.onerror = (ev) => {
      callbacks.onError(ev.error, ev.message);
    };

    rec.onend = () => {
      if (ended) return;
      ended = true;
      const captured = finalBuffer.trim();
      if (captured) {
        callbacks.onFinal(captured);
      }
      callbacks.onEnd();
    };

    rec.start();

    return {
      stop: () => rec.stop(),
      abort: () => rec.abort(),
    };
  }

  speak(text: string, options?: VoiceSpeakOptions): void {
    this.cancelSpeech();
    const seq = this.speechSeq;
    if (!this.isSynthesisSupported()) {
      options?.onStart?.();
      this.speechTimer = globalThis.setTimeout(() => {
        this.speechTimer = null;
        if (this.speechSeq !== seq) return;
        options?.onEnd?.();
      }, 1800);
      return;
    }

    const utterance = new SpeechSynthesisUtterance(text);
    utterance.lang = resolveSpeechLocale(options?.locale);
    utterance.rate = options?.rate ?? 1.02;
    utterance.pitch = options?.pitch ?? 1.0;

    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      this.clearSpeechTimer();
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
      // Safety fallback for headless / muted browsers that never fire onend.
      const maxMs = Math.min(14000, Math.max(2600, text.length * 85));
      this.speechTimer = globalThis.setTimeout(finish, maxMs);
    } catch {
      finish();
    }
  }

  cancelSpeech(): void {
    this.speechSeq += 1;
    this.clearSpeechTimer();
    if (this.isSynthesisSupported()) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // Ignore browser quirks when nothing is speaking.
      }
    }
  }
}

export const defaultWebSpeechAdapter: VoiceSpeechAdapter = new WebSpeechAdapter();

export type UseVoiceOptions = {
  initialState?: AgentState;
  onFinalTranscript: (text: string) => void;
  adapter?: VoiceSpeechAdapter;
  locale?: string;
};

export type UseVoiceReturn = {
  state: AgentState;
  setState: (s: AgentState) => void;
  recognitionSupported: boolean;
  synthesisSupported: boolean;
  micDenied: boolean;
  notice: string | null;
  interimTranscript: string;
  getLevel: () => number;
  subscribeLevel: (listener: () => void) => () => void;
  startListening: () => Promise<void>;
  stopListening: () => void;
  toggleListening: () => Promise<void>;
  speak: (text: string, onDone?: () => void) => void;
  interrupt: () => void;
  clearNotice: () => void;
};

const emptySubscribe = () => () => {};

export function useVoice({
  initialState = "idle",
  onFinalTranscript,
  adapter = defaultWebSpeechAdapter,
  locale,
}: UseVoiceOptions): UseVoiceReturn {
  const [state, setState] = useState<AgentState>(initialState);
  const stateRef = useRef<AgentState>(initialState);
  const setAgentState = useCallback((next: AgentState) => {
    stateRef.current = next;
    setState(next);
  }, []);
  const recognitionSupported = useSyncExternalStore(
    emptySubscribe,
    () => adapter.isRecognitionSupported(),
    () => false
  );
  const synthesisSupported = useSyncExternalStore(
    emptySubscribe,
    () => adapter.isSynthesisSupported(),
    () => false
  );
  const [micDenied, setMicDenied] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [interimTranscript, setInterimTranscript] = useState("");
  const levelRef = useRef<number>(initialState === "listening" ? 0.58 : 0);
  const levelListenersRef = useRef<Set<() => void>>(new Set());

  const setLevel = useCallback((next: number) => {
    if (levelRef.current === next) return;
    levelRef.current = next;
    levelListenersRef.current.forEach((listener) => listener());
  }, []);

  const getLevel = useCallback(() => levelRef.current, []);

  const subscribeLevel = useCallback((listener: () => void) => {
    levelListenersRef.current.add(listener);
    return () => {
      levelListenersRef.current.delete(listener);
    };
  }, []);

  const onFinalRef = useRef(onFinalTranscript);
  useEffect(() => {
    onFinalRef.current = onFinalTranscript;
  }, [onFinalTranscript]);

  const recognitionRef = useRef<VoiceRecognitionSession | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const rafRef = useRef<number | null>(null);
  const speechSeqRef = useRef(0);
  const manualStopRef = useRef(false);

  const stopMeter = useCallback(() => {
    if (rafRef.current !== null) {
      cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    }
    if (streamRef.current) {
      streamRef.current.getTracks().forEach((t) => t.stop());
      streamRef.current = null;
    }
    if (audioCtxRef.current) {
      audioCtxRef.current.close().catch(() => {});
      audioCtxRef.current = null;
    }
    setLevel(0);
  }, [setLevel]);

  const cancelSpeech = useCallback(() => {
    speechSeqRef.current += 1;
    adapter.cancelSpeech();
  }, [adapter]);

  const interrupt = useCallback(() => {
    cancelSpeech();
    manualStopRef.current = true;
    try {
      recognitionRef.current?.abort();
    } catch {
      // Ignore abort errors on inactive instance.
    }
    recognitionRef.current = null;
    stopMeter();
    setInterimTranscript("");
    setAgentState("idle");
  }, [cancelSpeech, setAgentState, stopMeter]);

  const stopListening = useCallback(() => {
    manualStopRef.current = true;
    try {
      recognitionRef.current?.stop();
    } catch {
      // Ignore if already stopped.
    }
    stopMeter();
  }, [stopMeter]);

  const startMeter = useCallback(async () => {
    if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
      return;
    }
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    streamRef.current = stream;
    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    const ctx = new AudioCtx();
    audioCtxRef.current = ctx;
    const source = ctx.createMediaStreamSource(stream);
    const analyser = ctx.createAnalyser();
    analyser.fftSize = 256;
    source.connect(analyser);
    const data = new Uint8Array(analyser.frequencyBinCount);
    let lastPct = -1;

    const tick = () => {
      analyser.getByteTimeDomainData(data);
      let sum = 0;
      for (let i = 0; i < data.length; i++) {
        const v = (data[i] - 128) / 128;
        sum += v * v;
      }
      const rms = Math.sqrt(sum / data.length);
      const nextLevel = Math.min(1, rms * 3.8);
      const nextPct = Math.round(nextLevel * 100);
      if (nextPct !== lastPct) {
        lastPct = nextPct;
        setLevel(nextLevel);
      }
      rafRef.current = requestAnimationFrame(tick);
    };
    tick();
  }, [setLevel]);

  const startListening = useCallback(async () => {
    // Interrupt any active speech immediately when the Tech Lead starts talking.
    cancelSpeech();
    setNotice(null);
    setInterimTranscript("");
    manualStopRef.current = false;

    if (!adapter.isRecognitionSupported()) {
      setNotice("Speech recognition isn't supported in this browser. Type your question below.");
      setAgentState("idle");
      return;
    }

    // Request mic permission only on first push-to-talk, never on page load.
    try {
      await startMeter();
      setMicDenied(false);
    } catch (err) {
      const name = err instanceof Error ? err.name : "";
      if (name === "NotAllowedError" || name === "PermissionDeniedError" || name === "SecurityError") {
        setMicDenied(true);
        setNotice("Microphone permission denied. Type your question below — everything still works.");
      } else {
        setNotice("No microphone available. Type your question below — everything still works.");
      }
      stopMeter();
      setAgentState("idle");
      return;
    }

    let deliveredFinal = false;
    try {
      const session = adapter.startRecognition(
        { locale: resolveSpeechLocale(locale) },
        {
          onInterim: (transcript) => {
            setInterimTranscript(transcript);
          },
          onFinal: (captured) => {
            deliveredFinal = true;
            onFinalRef.current(captured);
          },
          onError: (error) => {
            if (error === "not-allowed" || error === "service-not-allowed") {
              setMicDenied(true);
              setNotice("Microphone access blocked. Use the text input below instead.");
            } else if (error === "no-speech") {
              setNotice("Didn't catch anything. Use Push to talk to try again, or type below.");
            } else if (error !== "aborted") {
              setNotice(`Voice input stopped (${error}). You can type below.`);
            }
            stopMeter();
            recognitionRef.current = null;
            setAgentState("idle");
          },
          onEnd: () => {
            stopMeter();
            recognitionRef.current = null;
            setInterimTranscript("");
            if (!deliveredFinal) {
              setAgentState("idle");
            }
          },
        }
      );

      if (!session) {
        stopMeter();
        setNotice("Speech recognition isn't supported in this browser. Type your question below.");
        setAgentState("idle");
        return;
      }

      recognitionRef.current = session;
      setAgentState("listening");
    } catch {
      stopMeter();
      recognitionRef.current = null;
      setNotice("Could not start voice capture. Type your question below.");
      setAgentState("idle");
    }
  }, [adapter, cancelSpeech, locale, setAgentState, startMeter, stopMeter]);

  const toggleListening = useCallback(async () => {
    const current = stateRef.current;
    if (current === "speaking") {
      interrupt();
      return;
    }
    if (current === "listening") {
      stopListening();
      return;
    }
    if (current === "thinking") {
      return;
    }
    await startListening();
  }, [interrupt, stopListening, startListening]);

  const speak = useCallback(
    (text: string, onDone?: () => void) => {
      cancelSpeech();
      const seq = speechSeqRef.current;
      setNotice(null);
      adapter.speak(text, {
        locale: resolveSpeechLocale(locale),
        rate: 1.02,
        pitch: 1.0,
        onStart: () => {
          if (speechSeqRef.current === seq) {
            setAgentState("speaking");
          }
        },
        onEnd: () => {
          if (speechSeqRef.current !== seq) return;
          setAgentState("idle");
          onDone?.();
        },
      });
    },
    [adapter, cancelSpeech, locale, setAgentState]
  );

  const clearNotice = useCallback(() => setNotice(null), []);

  useEffect(() => {
    return () => {
      cancelSpeech();
      stopMeter();
      try {
        recognitionRef.current?.abort();
      } catch {
        // Ignore cleanup errors.
      }
    };
  }, [cancelSpeech, stopMeter]);

  return useMemo(
    () => ({
      state,
      setState: setAgentState,
      recognitionSupported,
      synthesisSupported,
      micDenied,
      notice,
      interimTranscript,
      getLevel,
      subscribeLevel,
      startListening,
      stopListening,
      toggleListening,
      speak,
      interrupt,
      clearNotice,
    }),
    [
      state,
      setAgentState,
      recognitionSupported,
      synthesisSupported,
      micDenied,
      notice,
      interimTranscript,
      getLevel,
      subscribeLevel,
      startListening,
      stopListening,
      toggleListening,
      speak,
      interrupt,
      clearNotice,
    ]
  );
}
