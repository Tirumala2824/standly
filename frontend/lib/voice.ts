"use client";

import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from "react";
import {
  BrowserSpeechSynthesisTtsProvider,
  BrowserWebSpeechSttProvider,
  ServerApiSttProvider,
  ServerApiTtsProvider,
  VoiceController,
  type VoiceError,
  type VoiceProviderMode,
  type VoiceSnapshot,
} from "@standly/voice";
import { postJSON } from "./api";
import type { AgentState } from "./types";

/** Explicit locale wins, then the browser language, then en-US. */
export function resolveSpeechLocale(explicitLocale?: string): string {
  const trimmed = explicitLocale?.trim();
  if (trimmed) return trimmed;
  if (typeof navigator !== "undefined" && navigator.language?.trim()) {
    return navigator.language.trim();
  }
  return "en-US";
}

export type UseVoiceOptions = {
  initialState?: AgentState;
  initialProviderMode?: VoiceProviderMode;
  onFinalTranscript: (text: string) => void;
  /** BCP-47 speech locale for recognition and synthesis; defaults to the browser language. */
  locale?: string;
};

export type UseVoiceReturn = {
  state: AgentState;
  setState: (s: AgentState) => void;
  providerMode: VoiceProviderMode;
  setProviderMode: (mode: VoiceProviderMode) => void;
  activeSttId: string;
  activeTtsId: string;
  autoSpeak: boolean;
  setAutoSpeak: (enabled: boolean) => void;
  recognitionSupported: boolean;
  synthesisSupported: boolean;
  micDenied: boolean;
  notice: string | null;
  error: VoiceError | null;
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

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

async function startAudioLevelMeter(onLevel: (level: number) => void): Promise<{ stop: () => void }> {
  if (prefersReducedMotion()) {
    onLevel(0);
    return { stop: () => {} };
  }
  if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) {
    return { stop: () => {} };
  }
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  const AudioCtx =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  const ctx = new AudioCtx();
  const source = ctx.createMediaStreamSource(stream);
  const analyser = ctx.createAnalyser();
  analyser.fftSize = 256;
  source.connect(analyser);
  const data = new Uint8Array(analyser.frequencyBinCount);
  let rafId: number | null = null;
  let stopped = false;
  let lastPct = -1;

  const tick = () => {
    if (stopped) return;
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
      onLevel(nextLevel);
    }
    rafId = requestAnimationFrame(tick);
  };
  tick();

  return {
    stop: () => {
      stopped = true;
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      stream.getTracks().forEach((t) => t.stop());
      ctx.close().catch(() => {});
      onLevel(0);
    },
  };
}

export function useVoice({
  initialState = "idle",
  initialProviderMode = "auto",
  onFinalTranscript,
  locale,
}: UseVoiceOptions): UseVoiceReturn {
  const [autoSpeak, setAutoSpeak] = useState(true);

  const controller = useMemo(() => {
    const browserStt = new BrowserWebSpeechSttProvider();
    const browserTts = new BrowserSpeechSynthesisTtsProvider();
    const serverStt = new ServerApiSttProvider(async (payload) => {
      const res = await postJSON<{
        transcript: string;
        fallback_required?: boolean;
        message?: string | null;
      }>("/api/voice/transcribe", payload);
      if (!res.ok) {
        throw new Error("Server transcription failed");
      }
      return res.data as {
        transcript: string;
        fallback_required?: boolean;
        message?: string | null;
      };
    });
    const serverTts = new ServerApiTtsProvider(async (payload) => {
      const res = await postJSON<{
        text: string;
        audio_base64?: string | null;
        mime_type?: string | null;
        fallback_required?: boolean;
      }>("/api/voice/synthesize", payload);
      if (!res.ok) {
        return { text: payload.text, fallback_required: true };
      }
      return res.data as {
        text: string;
        audio_base64?: string | null;
        mime_type?: string | null;
        fallback_required?: boolean;
      };
    }, browserTts);

    let ctrl!: VoiceController;
    ctrl = new VoiceController({
      initialState,
      initialProviderMode,
      lang: resolveSpeechLocale(locale),
      browserStt,
      serverStt,
      browserTts,
      serverTts,
      onFinalTranscript: () => {},
      requestMicMeter: () => startAudioLevelMeter((lvl) => ctrl.setLevel(lvl)),
    });
    return ctrl;
    // Intentionally construct one controller instance per component lifecycle.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    controller.setOnFinalTranscript(onFinalTranscript);
  }, [controller, onFinalTranscript]);

  useEffect(() => {
    return () => {
      controller.dispose();
    };
  }, [controller]);

  const serverSnapshot = useMemo<VoiceSnapshot>(
    () => ({
      state: initialState,
      providerMode: initialProviderMode,
      activeSttId: "browser-web-speech",
      activeTtsId: "browser-speech-synthesis",
      recognitionSupported: false,
      synthesisSupported: false,
      micDenied: false,
      notice: null,
      error: null,
      interimTranscript: "",
      level: initialState === "listening" ? 0.58 : 0,
    }),
    [initialProviderMode, initialState],
  );

  const snapshot = useSyncExternalStore(
    controller.subscribe,
    controller.getSnapshot,
    () => serverSnapshot,
  );

  const setState = useCallback((s: AgentState) => controller.setState(s), [controller]);
  const setProviderMode = useCallback(
    (mode: VoiceProviderMode) => controller.setProviderMode(mode),
    [controller],
  );
  const startListening = useCallback(() => controller.startListening(), [controller]);
  const stopListening = useCallback(() => controller.stopListening(), [controller]);
  const toggleListening = useCallback(() => controller.toggleListening(), [controller]);
  const speak = useCallback(
    (text: string, onDone?: () => void) => controller.speak(text, onDone),
    [controller],
  );
  const interrupt = useCallback(() => controller.interrupt(), [controller]);
  const clearNotice = useCallback(() => controller.clearNotice(), [controller]);

  const getLevel = controller.getLevel;
  const subscribeLevel = controller.subscribeLevel;

  return useMemo(
    () => ({
      state: snapshot.state,
      setState,
      providerMode: snapshot.providerMode,
      setProviderMode,
      activeSttId: snapshot.activeSttId,
      activeTtsId: snapshot.activeTtsId,
      autoSpeak,
      setAutoSpeak,
      recognitionSupported: snapshot.recognitionSupported,
      synthesisSupported: snapshot.synthesisSupported,
      micDenied: snapshot.micDenied,
      notice: snapshot.notice,
      error: snapshot.error,
      interimTranscript: snapshot.interimTranscript,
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
      snapshot,
      setState,
      setProviderMode,
      autoSpeak,
      getLevel,
      subscribeLevel,
      startListening,
      stopListening,
      toggleListening,
      speak,
      interrupt,
      clearNotice,
    ],
  );
}
