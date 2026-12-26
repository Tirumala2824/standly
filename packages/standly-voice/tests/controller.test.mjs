import assert from "node:assert/strict";
import fs from "node:fs";
import module from "node:module";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

module.registerHooks({
  resolve(specifier, context, nextResolve) {
    if ((specifier.startsWith("./") || specifier.startsWith("../")) && !path.extname(specifier) && context.parentURL) {
      const candidate = path.resolve(path.dirname(fileURLToPath(context.parentURL)), `${specifier}.ts`);
      if (fs.existsSync(candidate)) {
        return { url: pathToFileURL(candidate).href, shortCircuit: true };
      }
    }
    return nextResolve(specifier, context);
  },
});

const { VoiceController } = await import("../src/controller.ts");

function makeMockStt(id = "mock-stt", supported = true) {
  let activeCallbacks = null;
  return {
    id,
    label: id,
    aborted: false,
    stopped: false,
    isSupported: () => supported,
    async start(callbacks) {
      activeCallbacks = callbacks;
    },
    stop() {
      this.stopped = true;
      activeCallbacks?.onEnd();
    },
    abort() {
      this.aborted = true;
      activeCallbacks = null;
    },
    emitInterim(text) {
      activeCallbacks?.onInterim(text);
    },
    emitFinal(text) {
      activeCallbacks?.onFinal(text);
      activeCallbacks?.onEnd();
    },
    emitError(err) {
      activeCallbacks?.onError(err);
    },
  };
}

function makeMockTts(id = "mock-tts") {
  let currentOpts = null;
  return {
    id,
    label: id,
    spoken: [],
    cancelled: 0,
    isSupported: () => true,
    async speak(text, opts) {
      this.spoken.push(text);
      currentOpts = opts ?? null;
      opts?.onStart?.();
    },
    cancel() {
      this.cancelled += 1;
      currentOpts = null;
    },
    finish() {
      currentOpts?.onEnd?.();
      currentOpts = null;
    },
  };
}

describe("@standly/voice VoiceController", () => {
  it("transitions idle -> connecting -> listening -> final transcript", async () => {
    const stt = makeMockStt("browser-stt");
    const tts = makeMockTts("browser-tts");
    const states = [];
    const transcripts = [];

    const controller = new VoiceController({
      browserStt: stt,
      browserTts: tts,
      onFinalTranscript: (t) => transcripts.push(t),
    });

    controller.subscribe(() => states.push(controller.getSnapshot().state));

    await controller.startListening();
    assert.equal(controller.getSnapshot().state, "listening");
    assert.ok(states.includes("connecting"));

    stt.emitInterim("who is blocked");
    assert.equal(controller.getSnapshot().interimTranscript, "who is blocked");

    stt.emitFinal("who is blocked today");
    assert.deepEqual(transcripts, ["who is blocked today"]);
    assert.equal(controller.getSnapshot().interimTranscript, "");
  });

  it("releases a late microphone grant without restarting a cancelled query", async () => {
    const stt = makeMockStt();
    const transcripts = [];
    let stopped = false;
    const controller = new VoiceController({
      browserStt: stt,
      browserTts: makeMockTts(),
      onFinalTranscript: (text) => transcripts.push(text),
      requestMicMeter: async () => ({ stop: () => { stopped = true; } }),
    });
    const pending = controller.startListening();
    assert.equal(controller.getSnapshot().state, "connecting");
    controller.interrupt();
    await pending;
    stt.emitFinal("late transcript");
    assert.equal(stopped, true);
    assert.equal(controller.getSnapshot().state, "idle");
    assert.deepEqual(transcripts, []);
  });

  it("handles microphone permission denial with clean error state and text fallback notice", async () => {
    const stt = makeMockStt();
    const tts = makeMockTts();
    const controller = new VoiceController({
      browserStt: stt,
      browserTts: tts,
      onFinalTranscript: () => {},
      requestMicMeter: async () => {
        const err = new Error("Permission denied");
        err.name = "NotAllowedError";
        throw err;
      },
    });

    await controller.startListening();
    const snap = controller.getSnapshot();
    assert.equal(snap.state, "error");
    assert.equal(snap.micDenied, true);
    assert.equal(snap.error?.code, "mic_denied");
    assert.match(snap.notice ?? "", /Type your question below/);
  });

  it("supports interruption/barge-in while speaking and provider mode switching", async () => {
    const browserStt = makeMockStt("browser-stt");
    const serverStt = makeMockStt("server-stt");
    const browserTts = makeMockTts("browser-tts");
    const serverTts = makeMockTts("server-tts");

    const controller = new VoiceController({
      browserStt,
      serverStt,
      browserTts,
      serverTts,
      onFinalTranscript: () => {},
    });

    // Auto mode uses serverTts when provided
    controller.speak("Two blockers need attention.");
    assert.equal(controller.getSnapshot().state, "speaking");
    assert.equal(controller.getSnapshot().activeTtsId, "server-tts");

    // Interrupt stops speech and returns to idle
    controller.interrupt();
    assert.equal(controller.getSnapshot().state, "idle");
    assert.ok(serverTts.cancelled >= 1);

    // Switch to browser-only mode
    controller.setProviderMode("browser");
    assert.equal(controller.getSnapshot().activeSttId, "browser-stt");
    assert.equal(controller.getSnapshot().activeTtsId, "browser-tts");

    // Switch to server mode
    controller.setProviderMode("server");
    assert.equal(controller.getSnapshot().activeSttId, "server-stt");
    assert.equal(controller.getSnapshot().activeTtsId, "server-tts");
  });

  it("decouples level updates from snapshot subscribers and ignores stale speech callbacks", () => {
    const stt = makeMockStt("browser-stt");
    const tts = makeMockTts("browser-tts");
    const controller = new VoiceController({
      initialState: "listening",
      browserStt: stt,
      browserTts: tts,
      onFinalTranscript: () => {},
    });

    assert.equal(controller.getLevel(), 0.58);

    let snapshotNotifications = 0;
    let levelNotifications = 0;
    controller.subscribe(() => {
      snapshotNotifications += 1;
    });
    controller.subscribeLevel(() => {
      levelNotifications += 1;
    });

    controller.setLevel(0.25);
    controller.setLevel(0.75);
    assert.equal(controller.getLevel(), 0.75);
    assert.equal(levelNotifications, 2);
    assert.equal(snapshotNotifications, 0);

    let staleDoneFired = false;
    controller.speak("First utterance", () => {
      staleDoneFired = true;
    });
    controller.interrupt();
    // Simulate a late onEnd callback from the interrupted utterance.
    tts.finish();
    assert.equal(staleDoneFired, false);
    assert.equal(controller.getSnapshot().state, "idle");
  });
});
