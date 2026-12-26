"use client";

import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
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

export type UseVoiceOptions = {
  initialState?: AgentState;
  onFinalTranscript: (text: string) => void;
};

export type UseVoiceReturn = {
  state: AgentState;
  setState: (s: AgentState) => void;
  recognitionSupported: boolean;
  synthesisSupported: boolean;
  micDenied: boolean;
  notice: string | null;
  interimTranscript: string;
  level: number;
  startListening: () => Promise<void>;
  stopListening: () => void;
  toggleListening: () => Promise<void>;
  speak: (text: string, onDone?: () => void) => void;
  interrupt: () => void;
  clearNotice: () => void;
};

const emptySubscribe = () => () => {};

export function useVoice({ initialState = "idle", onFinalTranscript }: UseVoiceOptions): UseVoiceReturn {
  const [state, setState] = useState<AgentState>(initialState);
  const recognitionSupported = useSyncExternalStore(
    emptySubscribe,
    () => getRecognitionCtor() !== null,
    () => false
  );
  const synthesisSupported = useSyncExternalStore(
    emptySubscribe,
    () => typeof window !== "undefined" && "speechSynthesis" in window,
    () => false
  );
  const [micDenied, setMicDenied] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [interimTranscript, setInterimTranscript] = useState("");
  const [level, setLevel] = useState(initialState === "listening" ? 0.58 : 0);

  const onFinalRef = useRef(onFinalTranscript);
  useEffect(() => {
    onFinalRef.current = onFinalTranscript;
  }, [onFinalTranscript]);

  const recognitionRef = useRef<SpeechRecognitionLike | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const rafRef = useRef<number | null>(null);
  const finalBufferRef = useRef("");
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
  }, []);

  const cancelSpeech = useCallback(() => {
    if (typeof window !== "undefined" && "speechSynthesis" in window) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // Ignore browser quirks when nothing is speaking.
      }
    }
  }, []);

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
    setState("idle");
  }, [cancelSpeech, stopMeter]);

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
  }, []);

  const startListening = useCallback(async () => {
    // Interrupt any active speech immediately when the Tech Lead starts talking.
    cancelSpeech();
    setNotice(null);
    setInterimTranscript("");
    finalBufferRef.current = "";
    manualStopRef.current = false;

    const Ctor = getRecognitionCtor();
    if (!Ctor) {
      setNotice("Speech recognition isn't supported in this browser. Type your question below.");
      setState("idle");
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
      setState("idle");
      return;
    }

    const rec = new Ctor();
    rec.lang = "en-IN";
    rec.interimResults = true;
    rec.continuous = false;

    rec.onresult = (ev) => {
      let interim = "";
      let finals = finalBufferRef.current;
      for (let i = ev.resultIndex; i < ev.results.length; i++) {
        const chunk = ev.results[i][0].transcript;
        if (ev.results[i].isFinal) {
          finals += chunk + " ";
        } else {
          interim += chunk;
        }
      }
      finalBufferRef.current = finals;
      setInterimTranscript((finals + interim).trim());
    };

    rec.onerror = (ev) => {
      if (ev.error === "not-allowed" || ev.error === "service-not-allowed") {
        setMicDenied(true);
        setNotice("Microphone access blocked. Use the text input below instead.");
      } else if (ev.error === "no-speech") {
        setNotice("Didn't catch anything. Use Push to talk to try again, or type below.");
      } else if (ev.error !== "aborted") {
        setNotice(`Voice input stopped (${ev.error}). You can type below.`);
      }
      stopMeter();
      recognitionRef.current = null;
      setState("idle");
    };

    rec.onend = () => {
      stopMeter();
      recognitionRef.current = null;
      const captured = finalBufferRef.current.trim();
      setInterimTranscript("");
      if (captured) {
        onFinalRef.current(captured);
      } else if (!manualStopRef.current) {
        setState("idle");
      } else {
        setState("idle");
      }
    };

    recognitionRef.current = rec;
    setState("listening");
    try {
      rec.start();
    } catch {
      stopMeter();
      recognitionRef.current = null;
      setNotice("Could not start voice capture. Type your question below.");
      setState("idle");
    }
  }, [cancelSpeech, startMeter, stopMeter]);

  const toggleListening = useCallback(async () => {
    if (state === "speaking") {
      interrupt();
      return;
    }
    if (state === "listening") {
      stopListening();
      return;
    }
    if (state === "thinking") {
      return;
    }
    await startListening();
  }, [state, interrupt, stopListening, startListening]);

  const speak = useCallback(
    (text: string, onDone?: () => void) => {
      cancelSpeech();
      setNotice(null);
      if (typeof window === "undefined" || !("speechSynthesis" in window)) {
        setState("speaking");
        globalThis.setTimeout(() => {
          setState("idle");
          onDone?.();
        }, 1800);
        return;
      }

      const utterance = new SpeechSynthesisUtterance(text);
      utterance.rate = 1.02;
      utterance.pitch = 1.0;

      let settled = false;
      const finish = () => {
        if (settled) return;
        settled = true;
        setState("idle");
        onDone?.();
      };

      utterance.onstart = () => setState("speaking");
      utterance.onend = finish;
      utterance.onerror = finish;

      setState("speaking");
      try {
        window.speechSynthesis.speak(utterance);
        // Safety fallback for headless / muted browsers that never fire onend.
        const maxMs = Math.min(14000, Math.max(2600, text.length * 85));
        window.setTimeout(finish, maxMs);
      } catch {
        finish();
      }
    },
    [cancelSpeech]
  );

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

  return {
    state,
    setState,
    recognitionSupported,
    synthesisSupported,
    micDenied,
    notice,
    interimTranscript,
    level,
    startListening,
    stopListening,
    toggleListening,
    speak,
    interrupt,
    clearNotice: () => setNotice(null),
  };
}
