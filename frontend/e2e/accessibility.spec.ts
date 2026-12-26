import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

/** Automated WCAG 2.1 A/AA scan of the main screens. Fails on serious or critical violations. */
const PAGES = ["/", "/ask", "/review", "/dependencies", "/commitments", "/calls", "/brief", "/team"];

test.describe("accessibility", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/login");
    await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.waitForURL((u) => !u.pathname.startsWith("/login"));
  });

  for (const path of PAGES) {
    test(`no serious violations on ${path}`, async ({ page }) => {
      await page.goto(path);
      const result = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa"]).analyze();
      const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
    });
  }

  for (const path of ["/", "/dependencies"]) {
    test(`dependency graph edges are keyboard and screen-reader accessible on ${path}`, async ({ page }) => {
      await page.goto(path);

      const svg = page.locator(".graph-canvas svg");
      await expect(svg).toBeVisible();
      await expect(svg).toHaveAttribute("role", "group");
      await expect(svg).toHaveAttribute("aria-label", /Dependency map:/);

      const edges = svg.locator('g[role="button"]');
      const edgeCount = await edges.count();
      expect(edgeCount).toBeGreaterThan(1);

      const firstEdge = edges.first();
      await expect(firstEdge).toHaveAttribute("tabindex", "0");
      await expect(firstEdge).toHaveAttribute("aria-label", /.+ is waiting on .+ \((mutual wait|one-way wait)\): .+/);

      // Find two distinct edges that are not currently selected so we can verify Enter and Space activation.
      const unselectedIndices: number[] = [];
      for (let i = 0; i < edgeCount && unselectedIndices.length < 2; i++) {
        if ((await edges.nth(i).getAttribute("aria-pressed")) === "false") {
          unselectedIndices.push(i);
        }
      }
      expect(unselectedIndices.length).toBeGreaterThanOrEqual(2);

      // Focus and activate with Enter.
      const enterEdge = edges.nth(unselectedIndices[0]);
      await enterEdge.focus();
      await expect(enterEdge).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(enterEdge).toHaveAttribute("aria-pressed", "true");

      // Focus and activate with Space without scrolling the page.
      const spaceEdge = edges.nth(unselectedIndices[1]);
      await spaceEdge.focus();
      await expect(spaceEdge).toBeFocused();
      const scrollBefore = await page.evaluate(() => window.scrollY);
      await page.keyboard.press("Space");
      await expect(spaceEdge).toHaveAttribute("aria-pressed", "true");
      await expect(enterEdge).toHaveAttribute("aria-pressed", "false");
      const scrollAfter = await page.evaluate(() => window.scrollY);
      expect(scrollAfter).toBe(scrollBefore);

      // Mutual edges use a non-color dash pattern and matching dashed legend indicator.
      const mutualPaths = svg.locator('.g-edge[data-mutual="true"]');
      if ((await mutualPaths.count()) > 0) {
        const dashArray = await mutualPaths.first().evaluate((el) => getComputedStyle(el).strokeDasharray);
        expect(dashArray).not.toBe("none");
        const legendStyle = await page
          .locator(".legend i.mutual")
          .evaluate((el) => getComputedStyle(el).borderTopStyle);
        expect(legendStyle).toBe("dashed");
      }

      // Hit targets meet WCAG 2.2 SC 2.5.8 24px minimum size.
      const hitStrokeWidth = await svg
        .locator(".g-edge-hit")
        .first()
        .evaluate((el) => parseFloat(getComputedStyle(el).strokeWidth));
      expect(hitStrokeWidth).toBeGreaterThanOrEqual(24);

      // Equivalent button list items also meet 24px minimum height.
      await page.locator(".graph-side details summary").click();
      const listButtons = page.locator(".edge-list button");
      const buttonCount = await listButtons.count();
      expect(buttonCount).toBe(edgeCount);
      const firstBtnBox = await listButtons.first().boundingBox();
      expect(firstBtnBox).not.toBeNull();
      expect(firstBtnBox!.height).toBeGreaterThanOrEqual(24);

      // Verify clean axe-core scan on the page.
      const result = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
      const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
    });
  }

  test("/ask Space activates focused native controls without hijacking voice", async ({ page }) => {
    await page.goto("/ask", { waitUntil: "networkidle" });

    const pttBtn = page.locator(".ptt-btn");
    await expect(pttBtn).toHaveAttribute("data-mode", "idle");
    await expect(pttBtn).toHaveAttribute("aria-pressed", "false");
    await expect(page.locator(".kbd-strip kbd", { hasText: "Space" })).toHaveCount(0);

    // Pressing Space on a focused native button activates the button, not voice listening.
    const filterPill = page.locator(".filter-pill").nth(1);
    await filterPill.focus();
    await page.keyboard.press("Space");
    await expect(filterPill).toHaveClass(/\bactive\b/);
    await expect(pttBtn).toHaveAttribute("data-mode", "idle");
    await expect(pttBtn).toHaveAttribute("aria-pressed", "false");
    await expect(page.locator(".deck-notice")).toHaveCount(0);

    // Pressing Space on a focused link does not hijack voice listening.
    const link = page.locator("main a[href]").first();
    await link.focus();
    await page.keyboard.press("Space");
    await expect(pttBtn).toHaveAttribute("data-mode", "idle");
    await expect(pttBtn).toHaveAttribute("aria-pressed", "false");
    await expect(page.locator(".deck-notice")).toHaveCount(0);
  });

  test("/ask shortcut toggle disables / and r while keeping Escape active", async ({ page }) => {
    // Headless Linux Chrome has no TTS voices and fires utterance.onerror immediately;
    // stub speechSynthesis so playback stays active until Escape calls cancel().
    await page.addInitScript(() => {
      const mockSynth = {
        speaking: false,
        pending: false,
        paused: false,
        speak(utterance: SpeechSynthesisUtterance) {
          this.speaking = true;
          utterance.onstart?.(new Event("start") as SpeechSynthesisEvent);
        },
        cancel() {
          this.speaking = false;
        },
        pause() {},
        resume() {},
        getVoices() {
          return [];
        },
      };
      Object.defineProperty(window, "speechSynthesis", {
        configurable: true,
        value: mockSynth,
      });
    });

    await page.goto("/ask", { waitUntil: "networkidle" });

    const toggle = page.getByRole("button", { name: /Shortcuts:/ });
    const dockInput = page.locator(".dock-input");
    const deckCard = page.locator(".deck-card");
    const readBtn = page.locator(".deck-read-btn");

    // Shortcuts default to on.
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    await expect(readBtn.locator("kbd")).toHaveText("R");

    // "/" focuses the query input when no interactive element is focused.
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.keyboard.press("/");
    await expect(dockInput).toBeFocused();

    // "r" reads brief aloud, and Escape stops playback.
    await dockInput.blur();
    await page.keyboard.press("r");
    await expect(deckCard).toHaveAttribute("data-state", "speaking");
    await expect(readBtn.locator("kbd")).toHaveText("Esc");
    await page.keyboard.press("Escape");
    await expect(deckCard).toHaveAttribute("data-state", "idle");

    // Turning shortcuts off hides / and R hints and persists across reload.
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-pressed", "false");
    await expect(readBtn.locator("kbd")).toHaveCount(0);
    await expect(page.locator(".kbd-strip kbd", { hasText: "/" })).toHaveCount(0);
    await expect(page.locator(".kbd-strip kbd", { hasText: "R" })).toHaveCount(0);
    await expect(page.locator(".kbd-strip kbd", { hasText: "Esc" })).toHaveCount(1);

    // "/" and "r" no longer fire when shortcuts are off.
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.keyboard.press("/");
    await expect(dockInput).not.toBeFocused();
    await page.keyboard.press("r");
    await expect(deckCard).toHaveAttribute("data-state", "idle");

    // Persisted state survives reload.
    await page.reload({ waitUntil: "networkidle" });
    await expect(toggle).toHaveAttribute("aria-pressed", "false");
    await expect(readBtn.locator("kbd")).toHaveCount(0);

    // Escape still stops playback started via the Read aloud button even when shortcuts are off.
    await readBtn.click();
    await expect(deckCard).toHaveAttribute("data-state", "speaking");
    await expect(readBtn.locator("kbd")).toHaveText("Esc");
    await page.keyboard.press("Escape");
    await expect(deckCard).toHaveAttribute("data-state", "idle");
  });
});

test.describe("live regions and error identification", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/login");
    await page.getByRole("button", { name: /Meenakshi Rao/ }).click();
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.waitForURL((u) => !u.pathname.startsWith("/login"));
  });

  for (const path of ["/team", "/commitments", "/calls", "/access", "/ask"]) {
    test(`mounts persistent live region on ${path}`, async ({ page }) => {
      await page.goto(path);
      const regions = page.locator('[role="status"][aria-atomic="true"], [role="alert"][aria-atomic="true"]');
      await expect(regions.first()).toBeAttached();
    });
  }

  test("announces correction validation error and binds aria-invalid on /calls/[id]", async ({ page }) => {
    await page.goto("/calls");
    const callLink = page.locator('a[href^="/calls/"]').first();
    await expect(callLink).toBeVisible();
    await callLink.click();
    await page.waitForURL(/\/calls\/\d+/);

    const liveRegion = page.locator('[role="status"][aria-atomic="true"], [role="alert"][aria-atomic="true"]').first();
    await expect(liveRegion).toBeAttached();

    const openBtn = page.getByRole("button", { name: "Correct this update" });
    await openBtn.click();

    const saveBtn = page.getByRole("button", { name: "Save correction" });
    await saveBtn.click();

    const alert = page.locator('[role="alert"][aria-live="assertive"][aria-atomic="true"]');
    await expect(alert).toHaveText("Nothing changed");
    const alertId = await alert.getAttribute("id");
    expect(alertId).toBeTruthy();

    const blockersField = page.getByLabel(/Blockers/i);
    await expect(blockersField).toHaveAttribute("aria-invalid", "true");
    await expect(blockersField).toHaveAttribute("aria-describedby", alertId!);
    await expect(alert).not.toBeFocused();
  });

  test("announces debounced filter count and cited answer on /ask", async ({ page }) => {
    await page.goto("/ask");
    const politeRegion = page.locator('.sr-only[role="status"][aria-live="polite"][aria-atomic="true"]').first();
    await expect(politeRegion).toBeAttached();
    await expect(politeRegion).toHaveText("");

    const filterInput = page.getByLabel("Filter items");
    await filterInput.fill("zzzz-no-match-check");
    await expect(politeRegion).toContainText("0 open items", { timeout: 3000 });

    const firstPrompt = page.locator(".prompt-chip").first();
    if (await firstPrompt.count()) {
      await firstPrompt.click();
      await expect(page.locator(".answer-card")).toBeVisible({ timeout: 10000 });
      await expect(politeRegion).toContainText(/source/, { timeout: 5000 });
    }
  });

  test("announces sync status on /calls without moving focus", async ({ page }) => {
    await page.goto("/calls");
    const syncBtn = page.getByRole("button", { name: /Sync calls from Bolna/i });
    await syncBtn.click();
    const statusRegion = page.locator('[role="status"][aria-live="polite"][aria-atomic="true"], [role="alert"][aria-live="assertive"][aria-atomic="true"]').first();
    await expect(statusRegion).not.toHaveText("", { timeout: 10000 });
    await expect(statusRegion).not.toBeFocused();
  });
});
