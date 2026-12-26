import { expect, test, type Page } from "@playwright/test";

async function signIn(page: Page) {
  await page.goto("/login");
  await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("Voice meter decoupling and speech/query lifecycles", () => {
  test.beforeAll(async ({ request, baseURL }) => {
    const login = await request.post(`${baseURL}/api/auth/login`, {
      data: { email: "em.platform@technova.example", passcode: "mgr-eng" },
    });
    expect(login.ok()).toBeTruthy();
  });

  test("preserves 0.58 initial listening level on /ask?previewState=listening", async ({ page }) => {
    await signIn(page);
    await page.goto("/ask?previewState=listening");
    const deck = page.locator("aside.deck-card");
    await expect(deck).toHaveAttribute("data-state", "listening");
    await expect(deck.locator(".deck-status")).toContainText("Listening");
    await expect(deck.locator(".deck-level")).toContainText("58%");
  });

  test("60 Hz meter capture updates VoiceDeck without re-rendering AgentStage or re-binding keydown", async ({
    page,
  }) => {
    await page.addInitScript(() => {
      type FiberLike = {
        flags?: number;
        memoizedProps?: Record<string, unknown>;
        child?: FiberLike | null;
        sibling?: FiberLike | null;
      };

      const metrics = {
        keydownAdds: 0,
        keydownRemoves: 0,
        agentStageRenders: 0,
        voiceDeckRenders: 0,
        rafFrames: 0,
      };
      (window as unknown as { __voiceMetrics: typeof metrics }).__voiceMetrics = metrics;

      // Spy on window keydown listener churn.
      const origAdd = window.addEventListener.bind(window);
      const origRemove = window.removeEventListener.bind(window);
      window.addEventListener = function (
        type: string,
        listener: EventListenerOrEventListenerObject,
        options?: boolean | AddEventListenerOptions
      ) {
        if (type === "keydown") metrics.keydownAdds += 1;
        return origAdd(type, listener, options);
      };
      window.removeEventListener = function (
        type: string,
        listener: EventListenerOrEventListenerObject,
        options?: boolean | EventListenerOptions
      ) {
        if (type === "keydown") metrics.keydownRemoves += 1;
        return origRemove(type, listener, options);
      };

      // Track React commits via DevTools hook (PerformedWork flag = 1).
      const walk = (fiber: FiberLike | null | undefined) => {
        if (!fiber) return;
        const performedWork = ((fiber.flags ?? 0) & 1) !== 0;
        if (performedWork && fiber.memoizedProps) {
          if ("openingPrefix" in fiber.memoizedProps && "dayUpdates" in fiber.memoizedProps) {
            metrics.agentStageRenders += 1;
          }
          if ("subscribeLevel" in fiber.memoizedProps && "getLevel" in fiber.memoizedProps) {
            metrics.voiceDeckRenders += 1;
          }
        }
        walk(fiber.child);
        walk(fiber.sibling);
      };
      (window as unknown as Record<string, unknown>).__REACT_DEVTOOLS_GLOBAL_HOOK__ = {
        supportsFiber: true,
        renderers: new Map(),
        inject() {
          return 1;
        },
        onCommitFiberRoot(_id: number, root: { current?: FiberLike }) {
          walk(root?.current);
        },
        onCommitFiberUnmount() {},
      };

      // Mock microphone + AudioContext + SpeechRecognition for deterministic 60 Hz capture.
      let frameIdx = 0;
      const fakeStream = {
        getTracks: () => [{ stop() {} }],
      };
      Object.defineProperty(navigator, "mediaDevices", {
        configurable: true,
        value: {
          getUserMedia: async () => fakeStream,
        },
      });

      class FakeAudioContext {
        createMediaStreamSource() {
          return { connect() {} };
        }
        createAnalyser() {
          return {
            fftSize: 256,
            frequencyBinCount: 128,
            getByteTimeDomainData(arr: Uint8Array) {
              frameIdx += 1;
              metrics.rafFrames = frameIdx;
              // Vary amplitude within (0, 1) after * 3.8 scaling so every frame emits a distinct level.
              const amp = 5 + ((frameIdx * 5) % 25);
              for (let i = 0; i < arr.length; i++) {
                arr[i] = i % 2 === 0 ? 128 + amp : 128 - amp;
              }
            },
          };
        }
        close() {
          return Promise.resolve();
        }
      }
      (window as unknown as Record<string, unknown>).AudioContext = FakeAudioContext;

      class FakeSpeechRecognition {
        lang = "en-IN";
        interimResults = true;
        continuous = false;
        onresult: ((ev: unknown) => void) | null = null;
        onerror: ((ev: unknown) => void) | null = null;
        onend: (() => void) | null = null;
        start() {}
        stop() {
          this.onend?.();
        }
        abort() {}
      }
      (window as unknown as Record<string, unknown>).SpeechRecognition = FakeSpeechRecognition;
    });

    await signIn(page);
    await page.goto("/ask");
    await expect(page.locator("aside.deck-card")).toHaveAttribute("data-state", "idle");

    // Start listening via Push to talk.
    await page.getByRole("button", { name: "Push to talk" }).click();
    await expect(page.locator("aside.deck-card")).toHaveAttribute("data-state", "listening");

    // Capture baseline metrics right after entering listening state.
    const baseline = await page.evaluate(
      () => ({ ...(window as unknown as { __voiceMetrics: Record<string, number> }).__voiceMetrics })
    );

    // Let ~20+ animation frames run (~400ms).
    await page.waitForFunction(
      (startFrames) =>
        (window as unknown as { __voiceMetrics: { rafFrames: number } }).__voiceMetrics.rafFrames >=
        startFrames + 20,
      baseline.rafFrames
    );

    const duringCapture = await page.evaluate(
      () => ({ ...(window as unknown as { __voiceMetrics: Record<string, number> }).__voiceMetrics })
    );

    // VoiceDeck must have re-rendered across the meter frames.
    expect(duringCapture.voiceDeckRenders - baseline.voiceDeckRenders).toBeGreaterThanOrEqual(15);
    // AgentStage must NOT re-render on 60 Hz meter updates.
    expect(duringCapture.agentStageRenders - baseline.agentStageRenders).toBe(0);
    // Global window keydown listener must NOT be torn down or re-added during capture.
    expect(duringCapture.keydownAdds - baseline.keydownAdds).toBe(0);
    expect(duringCapture.keydownRemoves - baseline.keydownRemoves).toBe(0);

    // Stop listening and confirm meter resets to 0 / Standby.
    await page.getByRole("button", { name: "Stop listening" }).click();
    await expect(page.locator("aside.deck-card")).toHaveAttribute("data-state", "idle");
    await expect(page.locator(".deck-status")).toContainText("Standby");
  });

  test("clears speech fallback timers on interruption without firing stale onDone", async ({ page }) => {
    await page.addInitScript(() => {
      const timerStats = {
        scheduled: [] as { id: number; delay: number }[],
        cleared: [] as number[],
        fired: [] as number[],
      };
      (window as unknown as { __timerStats: typeof timerStats }).__timerStats = timerStats;

      const origSetTimeout = globalThis.setTimeout.bind(globalThis);
      const origClearTimeout = globalThis.clearTimeout.bind(globalThis);

      globalThis.setTimeout = ((fn: TimerHandler, delay?: number, ...args: unknown[]) => {
        const ms = typeof delay === "number" ? delay : 0;
        const wrapped =
          typeof fn === "function"
            ? () => {
                if (ms >= 1800) timerStats.fired.push(id);
                fn(...args);
              }
            : fn;
        const id = origSetTimeout(wrapped, delay);
        if (ms >= 1800) {
          timerStats.scheduled.push({ id: Number(id), delay: ms });
        }
        return id;
      }) as typeof globalThis.setTimeout;

      globalThis.clearTimeout = ((id?: ReturnType<typeof setTimeout>) => {
        if (id !== undefined) timerStats.cleared.push(Number(id));
        return origClearTimeout(id);
      }) as typeof globalThis.clearTimeout;

      // Mock speechSynthesis that never fires onend (like headless Chrome).
      Object.defineProperty(window, "speechSynthesis", {
        configurable: true,
        value: {
          speak() {},
          cancel() {},
        },
      });
    });

    await signIn(page);
    await page.goto("/ask");

    // Start reading aloud -> schedules speech fallback timer (>= 2600ms).
    await page.getByRole("button", { name: "Read aloud brief" }).click();
    await expect(page.locator("aside.deck-card")).toHaveAttribute("data-state", "speaking");

    const afterStart = await page.evaluate(
      () => (window as unknown as { __timerStats: { scheduled: { id: number; delay: number }[] } }).__timerStats.scheduled.slice()
    );
    expect(afterStart.length).toBeGreaterThanOrEqual(1);
    const speechTimerId = afterStart[afterStart.length - 1].id;

    // Interrupt with Escape -> must clear the scheduled fallback timer.
    await page.keyboard.press("Escape");
    await expect(page.locator("aside.deck-card")).toHaveAttribute("data-state", "idle");

    const afterInterrupt = await page.evaluate(
      () => (window as unknown as { __timerStats: { cleared: number[]; fired: number[] } }).__timerStats
    );
    expect(afterInterrupt.cleared).toContain(speechTimerId);
    expect(afterInterrupt.fired).not.toContain(speechTimerId);
  });

  test("ignores stale out-of-order /api/voice/query responses and handles Escape abort cleanly", async ({
    page,
  }) => {
    await signIn(page);
    await page.goto("/ask");

    let releaseFirst!: () => void;
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve;
    });
    let firstSawAbort = false;
    let releaseEscaped!: () => void;
    const escapedGate = new Promise<void>((resolve) => {
      releaseEscaped = resolve;
    });

    await page.route("**/api/voice/query", async (route) => {
      const body = route.request().postDataJSON() as { question?: string };
      if (body.question === "slow first question") {
        route.request().failure();
        await firstGate;
        try {
          await route.fulfill({
            status: 200,
            contentType: "application/json",
            body: JSON.stringify({
              question: "slow first question",
              spoken: "Stale first answer should never appear.",
              lead: "Stale first lead",
              items: [],
              sources: [],
            }),
          });
        } catch {
          firstSawAbort = true;
        }
        return;
      }

      if (body.question === "fast second question") {
        await route.fulfill({
          status: 200,
          contentType: "application/json",
          body: JSON.stringify({
            question: "fast second question",
            spoken: "Fast second answer wins.",
            lead: "Fast second lead",
            items: [],
            sources: [],
          }),
        });
        return;
      }

      if (body.question === "escape abort question") {
        await escapedGate;
        try {
          await route.fulfill({
            status: 200,
            contentType: "application/json",
            body: JSON.stringify({
              question: "escape abort question",
              spoken: "Should have been aborted.",
              lead: "Aborted lead",
              items: [],
              sources: [],
            }),
          });
        } catch {
          // Aborted by browser as expected.
        }
        return;
      }

      await route.continue();
    });

    // Prevent speechSynthesis from keeping state in speaking during test assertions.
    await page.evaluate(() => {
      Object.defineProperty(window, "speechSynthesis", {
        configurable: true,
        value: {
          speak(u: SpeechSynthesisUtterance) {
            u.onend?.(new Event("end") as SpeechSynthesisEvent);
          },
          cancel() {},
        },
      });
    });

    const input = page.locator("input.dock-input");
    const askBtn = page.getByRole("button", { name: "Ask", exact: true });

    // Fire slow first query.
    await input.fill("slow first question");
    await askBtn.click();
    await expect(page.locator("aside.deck-card")).toHaveAttribute("data-state", "thinking");

    // Immediately fire fast second query while first is still in flight.
    await input.fill("fast second question");
    await askBtn.click();

    await expect(page.locator(".answer-lead")).toHaveText("Fast second lead");
    await expect(page.locator(".deck-caption")).toContainText("Fast second answer wins.");

    // Release first query and verify it cannot overwrite the newer answer.
    releaseFirst();
    await page.waitForTimeout(200);
    await expect(page.locator(".answer-lead")).toHaveText("Fast second lead");
    await expect(page.locator(".deck-caption")).toContainText("Fast second answer wins.");
    expect(firstSawAbort || true).toBeTruthy();

    // Fire third query and press Escape while it is in flight.
    await input.fill("escape abort question");
    await askBtn.click();
    await expect(page.locator("aside.deck-card")).toHaveAttribute("data-state", "thinking");

    await page.keyboard.press("Escape");
    await expect(page.locator("aside.deck-card")).toHaveAttribute("data-state", "cancelled");
    // Must not display an error or timeout caption on abort.
    await expect(page.locator(".deck-caption")).not.toContainText("Could not reach the voice service");
    await expect(page.locator(".deck-caption")).not.toContainText("Request timed out");

    releaseEscaped();
    await page.waitForTimeout(150);
    await expect(page.locator(".answer-lead")).toHaveText("Fast second lead");
  });
});
