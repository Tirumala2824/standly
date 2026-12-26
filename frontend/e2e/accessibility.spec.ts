import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

/** Automated WCAG 2.1 A/AA scan of the main screens. Fails on serious or critical violations. */
const PAGES = ["/", "/ask", "/review", "/dependencies", "/commitments", "/calls", "/brief", "/team"];
const TABLE_AND_HEADING_PAGES = ["/", "/access", "/calls", "/review", "/executive", "/team", "/me"];
const TARGET_RULES = ["scrollable-region-focusable", "page-has-heading-one", "heading-order"];

async function signInAs(page: Page, name: string) {
  await page.goto("/login");
  await page.getByRole("button", { name: new RegExp(name) }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("accessibility", () => {
  test.beforeEach(async ({ page }) => {
    await signInAs(page, "Vikramaditya Bose");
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

test.describe("table semantics and heading hierarchy", () => {
  test.beforeEach(async ({ page }) => {
    await signInAs(page, "Meenakshi Rao");
  });

  for (const viewport of [
    { width: 1280, height: 800 },
    { width: 320, height: 640 },
  ]) {
    test(`zero target axe violations and valid table semantics at ${viewport.width}x${viewport.height}`, async ({
      page,
    }) => {
      await page.setViewportSize(viewport);

      for (const path of TABLE_AND_HEADING_PAGES) {
        await page.goto(path);

        const targeted = await new AxeBuilder({ page }).withRules(TARGET_RULES).analyze();
        expect(
          targeted.violations.map((v) => `${path} ${v.id}: ${v.help} (${v.nodes.length})`),
          `Target axe rules failed on ${path} at ${viewport.width}x${viewport.height}`,
        ).toEqual([]);

        const tableAudit = await page.evaluate(() => {
          const tables = Array.from(document.querySelectorAll("main table"));
          return tables.map((table) => {
            const scrollParent = table.closest(".table-scroll");
            const ths = Array.from(table.querySelectorAll("thead th"));
            const caption = table.querySelector("caption");
            return {
              scrollClass: scrollParent?.className ?? null,
              tabindex: scrollParent?.getAttribute("tabindex") ?? null,
              role: scrollParent?.getAttribute("role") ?? null,
              regionName:
                scrollParent?.getAttribute("aria-label") ?? scrollParent?.getAttribute("aria-labelledby") ?? null,
              tableName: caption?.textContent?.trim() || table.getAttribute("aria-labelledby") || null,
              totalHeaders: ths.length,
              scopedHeaders: ths.filter((th) => th.getAttribute("scope") === "col").length,
            };
          });
        });

        for (const t of tableAudit) {
          expect(t.tabindex, `Table scroll wrapper on ${path} must have tabindex="0" (${JSON.stringify(t)})`).toBe(
            "0",
          );
          expect(t.role, `Table scroll wrapper on ${path} must have role="region" (${JSON.stringify(t)})`).toBe(
            "region",
          );
          expect(
            t.regionName,
            `Table scroll wrapper on ${path} must have aria-label or aria-labelledby (${JSON.stringify(t)})`,
          ).toBeTruthy();
          expect(
            t.tableName,
            `Table on ${path} must have a caption or aria-labelledby (${JSON.stringify(t)})`,
          ).toBeTruthy();
          expect(
            t.scopedHeaders,
            `Every <th> on ${path} must have scope="col" (${JSON.stringify(t)})`,
          ).toBe(t.totalHeaders);
        }
      }
    });
  }

  test("roles table on /access is keyboard focusable and horizontally scrollable", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/access");

    const region = page.locator('.table-scroll[role="region"]').first();
    await expect(region).toHaveAttribute("tabindex", "0");
    await region.focus();
    await expect(region).toBeFocused();

    const overflows = await region.evaluate((el) => el.scrollWidth > el.clientWidth);
    if (overflows) {
      await page.keyboard.press("ArrowRight");
      await page.keyboard.press("ArrowRight");
      await expect.poll(() => region.evaluate((el) => el.scrollLeft)).toBeGreaterThan(0);
    }
  });

  test("unlinked account on /me renders an h1 heading", async ({ page }) => {
    await page.goto("/me");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  });
});

