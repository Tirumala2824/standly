import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

/** Automated WCAG 2.1/2.2 A/AA scan of the main screens. Fails on serious or critical violations. */
const PAGES = ["/", "/ask", "/review", "/dependencies", "/commitments", "/calls", "/brief", "/team"];
const TABLE_AND_HEADING_PAGES = ["/", "/access", "/calls", "/review", "/executive", "/team", "/me"];
const TARGET_RULES = ["scrollable-region-focusable", "page-has-heading-one", "heading-order"];

type ContrastFailure = {
  label: string;
  ratio: number;
  threshold: number;
  foreground: string;
  background: string;
};

type ContrastResult = {
  checked: number;
  failures: ContrastFailure[];
};

/**
 * Evaluates WCAG 2.2 contrast ratios directly in the browser for rendered controls,
 * status messages, mode pills, voice deck buttons, transcript speaker labels, and SVG edges.
 */
async function measureControlBorders(page: Page, selectors: string[], minRatio = 3): Promise<ContrastResult> {
  return page.evaluate(
    ({ selectors, minRatio }) => {
      type RGBA = [number, number, number, number];

      function parseColor(raw: string): RGBA | null {
        const m = raw.match(/rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+))?\s*\)/i);
        if (!m) return null;
        return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
      }

      function composite(fg: RGBA, bg: [number, number, number]): [number, number, number] {
        const a = fg[3];
        return [fg[0] * a + bg[0] * (1 - a), fg[1] * a + bg[1] * (1 - a), fg[2] * a + bg[2] * (1 - a)];
      }

      function luminance([r, g, b]: [number, number, number]): number {
        const lin = [r, g, b].map((c) => {
          const s = c / 255;
          return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
      }

      function contrastRatio(c1: [number, number, number], c2: [number, number, number]): number {
        const l1 = luminance(c1);
        const l2 = luminance(c2);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      }

      function effectiveBackground(el: Element | null): [number, number, number] {
        const chain: RGBA[] = [];
        let cur: Element | null = el;
        while (cur) {
          const bg = parseColor(getComputedStyle(cur).backgroundColor);
          if (bg && bg[3] > 0) chain.push(bg);
          if (bg && bg[3] >= 1) break;
          cur = cur.parentElement;
        }
        let rgb: [number, number, number] = [255, 255, 255];
        for (let i = chain.length - 1; i >= 0; i--) {
          rgb = composite(chain[i], rgb);
        }
        return rgb;
      }

      const failures: ContrastFailure[] = [];
      const seen = new Set<Element>();
      let checked = 0;

      for (const sel of selectors) {
        for (const el of document.querySelectorAll(sel)) {
          if (seen.has(el)) continue;
          seen.add(el);
          const style = getComputedStyle(el);
          if (style.display === "none" || style.visibility === "hidden") continue;
          const rect = el.getBoundingClientRect();
          if (rect.width === 0 || rect.height === 0) continue;
          if ("disabled" in el && (el as HTMLButtonElement | HTMLInputElement).disabled) continue;

          const borderWidth = parseFloat(style.borderTopWidth);
          if (!borderWidth) continue;
          const borderRgba = parseColor(style.borderTopColor);
          if (!borderRgba || borderRgba[3] === 0) continue;

          checked += 1;
          const parentBg = effectiveBackground(el.parentElement);
          const opacity = parseFloat(style.opacity || "1");
          const effectiveBorder = composite([borderRgba[0], borderRgba[1], borderRgba[2], borderRgba[3] * opacity], parentBg);
          const ratio = contrastRatio(effectiveBorder, parentBg);

          if (ratio < minRatio) {
            const cls = typeof el.className === "string" ? `.${el.className.trim().replace(/\s+/g, ".")}` : "";
            failures.push({
              label: `${el.tagName.toLowerCase()}${cls}`,
              ratio: Number(ratio.toFixed(2)),
              threshold: minRatio,
              foreground: style.borderTopColor,
              background: `rgb(${parentBg.map((v) => Math.round(v)).join(", ")})`,
            });
          }
        }
      }
      return { checked, failures };
    },
    { selectors, minRatio },
  );
}

async function signInAs(page: Page, name: string) {
  await page.context().clearCookies();
  await page.goto("/login");
  await page.getByRole("button", { name: new RegExp(name) }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

const AUTHENTICATED_STATIC_ROUTES: { path: string; expectedTitle: string }[] = [
  { path: "/", expectedTitle: "Today | Standly" },
  { path: "/review", expectedTitle: "Review | Standly" },
  { path: "/dependencies", expectedTitle: "Blockers & Dependencies | Standly" },
  { path: "/commitments", expectedTitle: "Commitments | Standly" },
  { path: "/calls", expectedTitle: "Calls | Standly" },
  { path: "/team", expectedTitle: "Team | Standly" },
  { path: "/brief", expectedTitle: "Daily Brief | Standly" },
  { path: "/ask", expectedTitle: "Ask | Standly" },
  { path: "/me", expectedTitle: "My Standup | Standly" },
  { path: "/executive", expectedTitle: "Executive Overview | Standly" },
  { path: "/access", expectedTitle: "Roles & Access | Standly" },
  { path: "/accounts", expectedTitle: "Accounts | Standly" },
  { path: "/integrations", expectedTitle: "Integrations | Standly" },
];

test.describe("accessibility", () => {
  test("login route has descriptive title and working skip link", async ({ page }) => {
    await page.goto("/login");
    await expect(page).toHaveTitle("Sign In | Standly");

    await page.keyboard.press("Tab");
    const skipLink = page.locator("a.skip-link");
    await expect(skipLink).toBeFocused();
    await expect(skipLink).toHaveText("Skip to main content");
    const box = await skipLink.boundingBox();
    expect(box).not.toBeNull();
    expect(box!.y).toBeGreaterThanOrEqual(0);

    await page.keyboard.press("Enter");
    await expect(page.locator("#main-content")).toBeFocused();
  });

  test.describe("authenticated routes", () => {
    test.beforeEach(async ({ page }) => {
      await page.goto("/login");
      await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
      await page.getByRole("button", { name: "Sign in" }).click();
      await page.waitForURL((u) => !u.pathname.startsWith("/login"));
    });

    for (const path of PAGES) {
      test(`no serious violations on ${path}`, async ({ page }) => {
        await page.goto(path);
        const result = await new AxeBuilder({ page })
          .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
          .analyze();
        const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
        expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
      });
    }

    test("all audited routes have unique descriptive titles and a skip link", async ({ page }) => {
      const titles = new Set<string>(["Sign In | Standly"]);

      for (const route of AUTHENTICATED_STATIC_ROUTES) {
        await page.goto(route.path);
        await expect(page).toHaveTitle(route.expectedTitle);
        titles.add(await page.title());

        const skipLink = page.locator("body > a.skip-link[href='#main-content']");
        await expect(skipLink).toHaveCount(1);
        await expect(page.locator("main#main-content")).toHaveAttribute("tabindex", "-1");
      }

      // Dynamic call detail route
      await page.goto("/calls");
      const firstCallHref = await page.locator("a[href^='/calls/']").first().getAttribute("href");
      expect(firstCallHref).toBeTruthy();
      await page.goto(firstCallHref!);
      const callTitle = await page.title();
      expect(callTitle).toMatch(/^Call #\d+ — .+ \| Standly$/);
      titles.add(callTitle);
      await expect(page.locator("body > a.skip-link[href='#main-content']")).toHaveCount(1);

      // Dynamic item detail route
      await page.goto("/");
      const firstItemHref = await page.locator("a[href^='/items/']").first().getAttribute("href");
      expect(firstItemHref).toBeTruthy();
      await page.goto(firstItemHref!);
      const itemTitle = await page.title();
      expect(itemTitle).toMatch(/^.+ \| Standly$/);
      expect(itemTitle).not.toBe("Standly");
      titles.add(itemTitle);
      await expect(page.locator("body > a.skip-link[href='#main-content']")).toHaveCount(1);

      // 1 login + 13 authenticated static + 2 dynamic = 16 distinct titles
      expect(titles.size).toBe(AUTHENTICATED_STATIC_ROUTES.length + 3);
    });

    test("skip link appears above sticky header on Tab and moves focus to main content", async ({ page }) => {
      await page.goto("/");
      await page.keyboard.press("Tab");
      const skipLink = page.locator("a.skip-link");
      await expect(skipLink).toBeFocused();

      const { skipZ, headerZ, skipBox } = await page.evaluate(() => {
        const skip = document.querySelector("a.skip-link") as HTMLElement;
        const header = document.querySelector(".topbar") as HTMLElement;
        return {
          skipZ: Number(getComputedStyle(skip).zIndex),
          headerZ: Number(getComputedStyle(header).zIndex),
          skipBox: skip.getBoundingClientRect(),
        };
      });
      expect(skipZ).toBeGreaterThan(headerZ);
      expect(skipBox.top).toBeGreaterThanOrEqual(0);
      expect(skipBox.height).toBeGreaterThan(20);

      await page.keyboard.press("Enter");
      await expect(page.locator("#main-content")).toBeFocused();
    });

    test("backward keyboard tabbing does not obscure focused elements behind sticky topbar", async ({ page }) => {
      await page.setViewportSize({ width: 1280, height: 700 });
      await page.goto("/commitments");

      const scrollPaddingTop = await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop));
      expect(scrollPaddingTop).toBeGreaterThanOrEqual(72);

      // Scroll to bottom and focus the last interactive element inside main
      await page.evaluate(() => {
        window.scrollTo(0, document.body.scrollHeight);
        const focusables = Array.from(
          document.querySelectorAll<HTMLElement>("#main-content a[href], #main-content button:not([disabled]), #main-content input:not([disabled])"),
        );
        focusables[focusables.length - 1]?.focus();
      });

      // Shift+Tab backward up the page and verify no focused element in main is hidden behind .topbar
      for (let i = 0; i < 12; i++) {
        await page.keyboard.press("Shift+Tab");
        const check = await page.evaluate(() => {
          const el = document.activeElement as HTMLElement | null;
          const main = document.getElementById("main-content");
          const topbar = document.querySelector(".topbar");
          if (!el || !main || !topbar || !main.contains(el)) return { inMain: false, obscured: false };
          const r = el.getBoundingClientRect();
          const h = topbar.getBoundingClientRect();
          // Obscured if element's entire vertical span is above or under the sticky header bottom
          const completelyHidden = r.bottom <= h.bottom;
          return { inMain: true, obscured: completelyHidden };
        });
        if (check.inMain) {
          expect(check.obscured).toBe(false);
        }
      }
    });

    test("mobile navigation drawer closes on Escape and restores focus to menu button", async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 844 });
      await page.goto("/");

      const menuBtn = page.locator("button.menu-btn");
      await expect(menuBtn).toBeVisible();
      await expect(menuBtn).toHaveAttribute("aria-expanded", "false");

      await menuBtn.click();
      await expect(menuBtn).toHaveAttribute("aria-expanded", "true");
      await expect(page.locator("#primary-nav")).toBeVisible();

      // Move focus inside the drawer, then press Escape
      await page.keyboard.press("Tab");
      await page.keyboard.press("Escape");

      await expect(menuBtn).toHaveAttribute("aria-expanded", "false");
      await expect(page.locator("header.topbar")).toHaveAttribute("data-menu", "closed");
      await expect(menuBtn).toBeFocused();
    });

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
});

test.describe("live regions and error identification", () => {
  test.beforeEach(async ({ page }) => {
    await signInAs(page, "Meenakshi Rao");
  });

  for (const path of ["/team", "/commitments", "/calls", "/access", "/ask"]) {
    test(`mounts persistent live region on ${path}`, async ({ page }) => {
      await page.goto(path);
      const regions = page.locator('[role="status"][aria-atomic="true"], [role="alert"][aria-atomic="true"]');
      await expect(regions.first()).toBeAttached();
    });
  }

  test("VoiceDeck accessible name, focus outline, and live region on /ask", async ({ page }) => {
    await page.goto("/ask");

    const readBtn = page.locator(".deck-read-btn");
    await expect(readBtn).toBeVisible();
    await expect(readBtn).toHaveAccessibleName("Read aloud brief");
    await expect(readBtn.locator("kbd")).toHaveAttribute("aria-hidden", "true");

    await readBtn.focus();
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Tab");
    await expect(readBtn).toBeFocused();
    const outline = await readBtn.evaluate((el) => {
      const style = window.getComputedStyle(el);
      return {
        outlineStyle: style.outlineStyle,
        outlineWidth: style.outlineWidth,
        outlineColor: style.outlineColor,
        outlineOffset: style.outlineOffset,
      };
    });
    expect(outline.outlineStyle).toBe("solid");
    expect(outline.outlineWidth).toBe("2px");
    expect(outline.outlineColor).toBe("rgb(200, 255, 62)");
    expect(outline.outlineOffset).toBe("2px");

    const status = page.locator(".deck-status");
    await expect(status).toHaveAttribute("role", "status");
    await expect(status).toHaveAttribute("aria-live", "polite");
    await expect(status).toHaveAttribute("aria-atomic", "true");
    await expect(status).toHaveText("Standby");

    await page.goto("/ask?previewState=listening");
    await expect(status).toHaveText("Listening");
    await expect(status).not.toContainText("%");
    const levelReadout = page.locator(".deck-level");
    await expect(levelReadout).toHaveAttribute("aria-hidden", "true");
    await expect(levelReadout).toContainText("%");
    await expect(page.locator(".eq-stage")).toHaveAttribute("aria-label", "Voice line: Listening");

    await page.goto("/ask?previewState=speaking");
    await expect(readBtn).toHaveAccessibleName("Stop audio");
    await expect(readBtn).toContainText("Stop");
    await expect(status).toHaveText("Speaking");
  });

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
    const syncBtn = page.getByRole("button", { name: /Sync calls/i });
    await syncBtn.click();
    const statusRegion = page.locator('[role="status"][aria-live="polite"][aria-atomic="true"], [role="alert"][aria-live="assertive"][aria-atomic="true"]').first();
    await expect(statusRegion).not.toHaveText("", { timeout: 10000 });
    await expect(statusRegion).not.toBeFocused();
  });

  test("FilterPillGroup exposes aria-pressed and named groups on /ask", async ({ page }) => {
    await page.goto("/ask");
    const kindGroup = page.getByRole("group", { name: "Filter by kind" });
    await expect(kindGroup).toBeVisible();

    const kindButtons = kindGroup.locator("button.filter-pill");
    const count = await kindButtons.count();
    expect(count).toBeGreaterThan(1);

    const allBtn = kindButtons.first();
    await expect(allBtn).toHaveAttribute("aria-pressed", "true");
    await expect(allBtn).toHaveClass(/\bactive\b/);

    const secondBtn = kindButtons.nth(1);
    await expect(secondBtn).toHaveAttribute("aria-pressed", "false");
    await secondBtn.click();
    await expect(secondBtn).toHaveAttribute("aria-pressed", "true");
    await expect(secondBtn).toHaveClass(/\bactive\b/);
    await expect(allBtn).toHaveAttribute("aria-pressed", "false");

    const teamGroup = page.getByRole("group", { name: "Filter by team" });
    if ((await teamGroup.count()) > 0) {
      const teamBtn = teamGroup.locator("button.filter-pill").first();
      await expect(teamBtn).toHaveAttribute("aria-pressed", "false");
      await teamBtn.click();
      await expect(teamBtn).toHaveAttribute("aria-pressed", "true");
      await expect(teamBtn).toHaveClass(/\bactive\b/);
    }
  });

  test("FilterPillGroup exposes aria-pressed and named groups on /team", async ({ page }) => {
    await page.goto("/team");
    const roleGroup = page.getByRole("group", { name: "Filter by role" });
    await expect(roleGroup).toBeVisible();

    const roleButtons = roleGroup.locator("button.filter-pill");
    expect(await roleButtons.count()).toBeGreaterThan(1);
    await expect(roleButtons.first()).toHaveAttribute("aria-pressed", "true");

    const nextRole = roleButtons.nth(1);
    await expect(nextRole).toHaveAttribute("aria-pressed", "false");
    await nextRole.click();
    await expect(nextRole).toHaveAttribute("aria-pressed", "true");
    await expect(nextRole).toHaveClass(/\bactive\b/);
    await expect(roleButtons.first()).toHaveAttribute("aria-pressed", "false");

    const teamGroup = page.getByRole("group", { name: "Filter by team" });
    if ((await teamGroup.count()) > 0) {
      const teamBtn = teamGroup.locator("button.filter-pill").first();
      await expect(teamBtn).toHaveAttribute("aria-pressed", "false");
      await teamBtn.click();
      await expect(teamBtn).toHaveAttribute("aria-pressed", "true");
    }
  });

  test("FilterPillGroup uses fieldset/legend, aria-pressed, and passes axe on /access", async ({ page }) => {
    await page.goto("/access");

    const result = await new AxeBuilder({ page }).include("form").withTags(["wcag2a", "wcag2aa"]).analyze();
    const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);

    const permsFieldset = page.locator("fieldset.field-group", { has: page.locator("legend.field-group-label", { hasText: /^Permissions/ }) });
    await expect(permsFieldset).toBeVisible();
    const permButtons = permsFieldset.locator("button.filter-pill");
    expect(await permButtons.count()).toBeGreaterThan(0);

    const firstPerm = permButtons.first();
    const initialPressed = await firstPerm.getAttribute("aria-pressed");
    expect(["true", "false"]).toContain(initialPressed);
    await firstPerm.click();
    await expect(firstPerm).toHaveAttribute("aria-pressed", initialPressed === "true" ? "false" : "true");

    const canSeeFieldset = page.locator("fieldset.field-group", { has: page.locator("legend.field-group-label", { hasText: /^Can see/ }) });
    await expect(canSeeFieldset).toBeVisible();
    const allRolesBtn = canSeeFieldset.getByRole("button", { name: "All roles" });
    await expect(allRolesBtn).toHaveAttribute("aria-pressed", "false");
    await allRolesBtn.click();
    await expect(allRolesBtn).toHaveAttribute("aria-pressed", "true");
    await expect(allRolesBtn).toHaveClass(/\bactive\b/);
  });

  for (const { path, navName } of [
    { path: "/calls", navName: "Filter by source" },
    { path: "/commitments", navName: "Commitment view" },
    { path: "/review", navName: "Filter by decision" },
  ]) {
    test(`FilterLinkTabs exposes aria-current="page" on ${path}`, async ({ page }) => {
      await page.goto(path);
      const nav = page.getByRole("navigation", { name: navName });
      await expect(nav).toBeVisible();

      const activeLinks = nav.locator('a.filter-pill[aria-current="page"]');
      await expect(activeLinks).toHaveCount(1);
      await expect(activeLinks.first()).toHaveClass(/\bactive\b/);

      const inactiveLinks = nav.locator('a.filter-pill:not([aria-current="page"])');
      const inactiveCount = await inactiveLinks.count();
      expect(inactiveCount).toBeGreaterThan(0);
      for (let i = 0; i < inactiveCount; i++) {
        await expect(inactiveLinks.nth(i)).not.toHaveAttribute("aria-current");
        await expect(inactiveLinks.nth(i)).not.toHaveClass(/\bactive\b/);
      }

      const targetLink = inactiveLinks.first();
      const targetHref = await targetLink.getAttribute("href");
      await targetLink.click();
      await expect(nav.locator(`a.filter-pill[href="${targetHref}"]`)).toHaveAttribute("aria-current", "page");
    });
  }

  test("WCAG 2.2 SC 2.5.8: non-inline interactive targets are at least 24x24px across routes", async ({ page }) => {
    for (const path of PAGES) {
      await page.goto(path, { waitUntil: "networkidle" });
      const undersized = await page.evaluate((currentPath) => {
        const selector = 'a[href], button, input:not([type="hidden"]), select, textarea, summary, [role="button"], [role="link"]';
        const bad: string[] = [];
        for (const el of Array.from(document.querySelectorAll(selector))) {
          const style = window.getComputedStyle(el);
          if (style.display === "none" || style.visibility === "hidden" || style.opacity === "0") continue;
          const rect = el.getBoundingClientRect();
          if (rect.width === 0 || rect.height === 0) continue;
          const isInlineProseLink =
            el.tagName === "A" &&
            style.display === "inline" &&
            Boolean(el.closest("p, .callout-dashed, .brief-doc li")) &&
            !el.classList.contains("action-link");
          if (isInlineProseLink) continue;
          if (rect.width < 23.9 || rect.height < 23.9) {
            bad.push(`${currentPath}: <${el.tagName.toLowerCase()}> "${(el.textContent || "").trim().slice(0, 40)}" (${rect.width.toFixed(1)}x${rect.height.toFixed(1)})`);
          }
        }
        return bad;
      }, path);
      expect(undersized).toEqual([]);
    }
  });

  test("ActionLink and RowActionButton expose entity context and visible disabledReason", async ({ page }) => {
    await page.goto("/", { waitUntil: "networkidle" });
    await expect(page.getByRole("button", { name: /^Call Rahul Mehta$/ })).toBeVisible();
    await expect(page.getByRole("button", { name: /^Skip today Rahul Mehta$/ })).toBeVisible();

    await page.goto("/team", { waitUntil: "networkidle" });
    const blockedCall = page.getByRole("button", { name: /^Call Farah Khan$/ });
    await expect(blockedCall).toBeDisabled();
    await expect(blockedCall).toHaveAccessibleDescription("Consent required");
    await expect(page.locator(".row-action-reason", { hasText: "Consent required" }).first()).toBeVisible();
  });
});

async function gotoReady(page: Page, path: string) {
  await page.goto(path);
  await expect(page.getByRole("status", { name: "Loading" })).toHaveCount(0);
}

test.describe("WCAG 2.2 contrast gate", () => {
  test.beforeEach(async ({ page }) => {
    await signInAs(page, "Vikramaditya Bose");
  });

  test("controls, status messages, mode pills, transcript labels, voice deck, and SVG edges meet WCAG 2.2 contrast", async ({
    page,
  }) => {
    // 1. Form controls and ghost buttons across core interactive routes (>= 3:1 border contrast)
    const controlSelectors = [
      'input:not([type="checkbox"]):not([type="radio"]):not([type="hidden"])',
      "select",
      "textarea",
      ".btn-ghost",
      ".dock-submit",
    ];
    for (const path of ["/", "/team", "/ask"]) {
      await gotoReady(page, path);
      const { checked, failures } = await measureControlBorders(page, controlSelectors, 3);
      expect(checked, `expected rendered bordered controls on ${path}`).toBeGreaterThan(0);
      expect(failures, `border contrast failures on ${path}`).toEqual([]);
    }

    // 2. Voice deck read button on /ask (>= 3:1 border contrast against --deck)
    await gotoReady(page, "/ask");
    await expect(page.locator(".deck-read-btn")).toBeVisible();
    const deckResult = await measureControlBorders(page, [".deck-read-btn"], 3);
    expect(deckResult.checked, "expected .deck-read-btn on /ask").toBeGreaterThan(0);
    expect(deckResult.failures, "voice deck button border contrast").toEqual([]);

    // 3. Dependency graph SVG edges on /dependencies (>= 3:1 stroke contrast against --bg)
    await gotoReady(page, "/dependencies");
    await expect(page.locator(".g-edge").first()).toBeVisible();
    const edgeResult = await page.evaluate(() => {
      type RGBA = [number, number, number, number];
      function parseColor(raw: string): RGBA | null {
        const m = raw.match(/rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+))?\s*\)/i);
        if (!m) return null;
        return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
      }
      function composite(fg: RGBA, bg: [number, number, number]): [number, number, number] {
        const a = fg[3];
        return [fg[0] * a + bg[0] * (1 - a), fg[1] * a + bg[1] * (1 - a), fg[2] * a + bg[2] * (1 - a)];
      }
      function luminance([r, g, b]: [number, number, number]): number {
        const lin = [r, g, b].map((c) => {
          const s = c / 255;
          return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
      }
      function contrastRatio(c1: [number, number, number], c2: [number, number, number]): number {
        const l1 = luminance(c1);
        const l2 = luminance(c2);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      }

      const canvas = document.querySelector(".graph-canvas");
      const canvasBgRgba = canvas ? parseColor(getComputedStyle(canvas).backgroundColor) : null;
      const canvasBg: [number, number, number] = canvasBgRgba
        ? [canvasBgRgba[0], canvasBgRgba[1], canvasBgRgba[2]]
        : [248, 248, 246];

      const failures: ContrastFailure[] = [];
      let checked = 0;
      for (const edge of document.querySelectorAll(".g-edge")) {
        const style = getComputedStyle(edge);
        const stroke = parseColor(style.stroke);
        if (!stroke) continue;
        checked += 1;
        const opacity = parseFloat(style.opacity || "1") * parseFloat(style.strokeOpacity || "1");
        const effective = composite([stroke[0], stroke[1], stroke[2], stroke[3] * opacity], canvasBg);
        const ratio = contrastRatio(effective, canvasBg);
        if (ratio < 3) {
          failures.push({
            label: `.g-edge[data-mutual="${edge.getAttribute("data-mutual")}"]`,
            ratio: Number(ratio.toFixed(2)),
            threshold: 3,
            foreground: `${style.stroke} @ opacity ${opacity}`,
            background: `rgb(${canvasBg.join(", ")})`,
          });
        }
      }
      return { checked, failures };
    });
    expect(edgeResult.checked, "expected .g-edge SVG paths on /dependencies").toBeGreaterThan(0);
    expect(edgeResult.failures, "dependency graph SVG edge contrast").toEqual([]);

    // 4. Status messages (.msg.ok, .msg.err on --surface and --raised), mode pills (demo & live),
    //    and transcript speaker labels (.transcript .who on --raised and --deck) (>= 4.5:1)
    await gotoReady(page, "/");
    await expect(page.locator(".mode-pill").first()).toBeVisible();
    const textFailures = await page.evaluate(() => {
      type RGBA = [number, number, number, number];
      function parseColor(raw: string): RGBA | null {
        const m = raw.match(/rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+))?\s*\)/i);
        if (!m) return null;
        return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
      }
      function composite(fg: RGBA, bg: [number, number, number]): [number, number, number] {
        const a = fg[3];
        return [fg[0] * a + bg[0] * (1 - a), fg[1] * a + bg[1] * (1 - a), fg[2] * a + bg[2] * (1 - a)];
      }
      function luminance([r, g, b]: [number, number, number]): number {
        const lin = [r, g, b].map((c) => {
          const s = c / 255;
          return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
      }
      function contrastRatio(c1: [number, number, number], c2: [number, number, number]): number {
        const l1 = luminance(c1);
        const l2 = luminance(c2);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      }
      function effectiveBackground(el: Element | null): [number, number, number] {
        const chain: RGBA[] = [];
        let cur: Element | null = el;
        while (cur) {
          const bg = parseColor(getComputedStyle(cur).backgroundColor);
          if (bg && bg[3] > 0) chain.push(bg);
          if (bg && bg[3] >= 1) break;
          cur = cur.parentElement;
        }
        let rgb: [number, number, number] = [255, 255, 255];
        for (let i = chain.length - 1; i >= 0; i--) {
          rgb = composite(chain[i], rgb);
        }
        return rgb;
      }

      const failures: ContrastFailure[] = [];
      function checkText(el: Element, label: string, minRatio = 4.5) {
        const style = getComputedStyle(el);
        const fg = parseColor(style.color);
        if (!fg) return;
        const bg = effectiveBackground(el);
        const opacity = parseFloat(style.opacity || "1");
        const effectiveFg = composite([fg[0], fg[1], fg[2], fg[3] * opacity], bg);
        const ratio = contrastRatio(effectiveFg, bg);
        if (ratio < minRatio) {
          failures.push({
            label,
            ratio: Number(ratio.toFixed(2)),
            threshold: minRatio,
            foreground: `${style.color} @ opacity ${opacity}`,
            background: `rgb(${bg.map((v) => Math.round(v)).join(", ")})`,
          });
        }
      }

      // Check rendered mode pill on the page
      const liveRenderedPill = document.querySelector(".mode-pill");
      if (liveRenderedPill) checkText(liveRenderedPill, "rendered .mode-pill");

      // Probe stylesheet rules for states not simultaneously active on the default demo dashboard
      const probe = document.createElement("div");
      probe.setAttribute("aria-hidden", "true");
      probe.innerHTML = `
        <div class="panel">
          <div class="msg ok">Saved</div>
          <div class="msg err">Failed</div>
        </div>
        <div class="review-form">
          <div class="msg ok">Saved on raised</div>
          <div class="msg err">Failed on raised</div>
        </div>
        <div class="mode-banner" data-mode="live">
          <span class="mode-pill">LIVE</span>
        </div>
        <div class="transcript">
          <p data-speaker="assistant"><span class="who">Standly agent</span>Hello</p>
          <p data-speaker="user"><span class="who">Engineer</span>Hi</p>
        </div>
      `;
      document.body.appendChild(probe);
      try {
        checkText(probe.querySelector(".panel .msg.ok")!, ".msg.ok on --surface");
        checkText(probe.querySelector(".panel .msg.err")!, ".msg.err on --surface");
        checkText(probe.querySelector(".review-form .msg.ok")!, ".msg.ok on --raised");
        checkText(probe.querySelector(".review-form .msg.err")!, ".msg.err on --raised");
        checkText(probe.querySelector('.mode-banner[data-mode="live"] .mode-pill')!, '.mode-banner[data-mode="live"] .mode-pill');
        checkText(probe.querySelector('.transcript p[data-speaker="assistant"] .who')!, '.transcript assistant .who');
        checkText(probe.querySelector('.transcript p[data-speaker="user"] .who')!, '.transcript user .who');
      } finally {
        probe.remove();
      }

      return failures;
    });
    expect(textFailures, "text contrast failures").toEqual([]);

    // 5. Role manager form controls on /access (requires roles:manage)
    await signInAs(page, "Meenakshi Rao");
    await gotoReady(page, "/access");
    const accessResult = await measureControlBorders(page, controlSelectors, 3);
    expect(accessResult.checked, "expected rendered bordered controls on /access").toBeGreaterThan(0);
    expect(accessResult.failures, "border contrast failures on /access").toEqual([]);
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

test.describe("semantic tokens, callout-warn, form labels, and reduced-motion guardrails", () => {
  test.beforeEach(async ({ page }) => {
    await signInAs(page, "Meenakshi Rao");
  });

  test(".callout-warn and .tag::before semantic dots meet WCAG 2.2 contrast thresholds", async ({ page }) => {
    await gotoReady(page, "/");

    const failures = await page.evaluate(() => {
      type RGBA = [number, number, number, number];
      function parseColor(raw: string): RGBA | null {
        const m = raw.match(/rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+))?\s*\)/i);
        if (!m) return null;
        return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
      }
      function composite(fg: RGBA, bg: [number, number, number]): [number, number, number] {
        const a = fg[3];
        return [fg[0] * a + bg[0] * (1 - a), fg[1] * a + bg[1] * (1 - a), fg[2] * a + bg[2] * (1 - a)];
      }
      function luminance([r, g, b]: [number, number, number]): number {
        const lin = [r, g, b].map((c) => {
          const s = c / 255;
          return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
      }
      function contrastRatio(c1: [number, number, number], c2: [number, number, number]): number {
        const l1 = luminance(c1);
        const l2 = luminance(c2);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      }

      const issues: ContrastFailure[] = [];
      const probe = document.createElement("div");
      probe.setAttribute("aria-hidden", "true");
      probe.innerHTML = `
        <div class="panel">
          <div class="callout-warn" id="probe-warn-surface"><strong>Approval required:</strong> Check action</div>
          <span class="tag" data-tone="neg">Blocked</span>
          <span class="tag" data-tone="warn">Pending</span>
          <span class="tag" data-tone="pos">Active</span>
          <span class="tag" data-tone="quiet">Quiet</span>
        </div>
        <div id="probe-bg-wrap" style="background: var(--bg);">
          <div class="callout-warn" id="probe-warn-bg">Warning on page bg</div>
        </div>
      `;
      document.body.appendChild(probe);

      try {
        const surface: [number, number, number] = [255, 255, 255];
        const bg: [number, number, number] = [248, 248, 246];
        const raised: [number, number, number] = [242, 242, 239];

        // 1. Check .callout-warn text (>= 4.5:1) and border (>= 3:1)
        for (const [id, parentBg, parentName] of [
          ["probe-warn-surface", surface, "--surface"],
          ["probe-warn-bg", bg, "--bg"],
        ] as const) {
          const el = probe.querySelector(`#${id}`)!;
          const style = getComputedStyle(el);
          const bgRgba = parseColor(style.backgroundColor);
          const fgRgba = parseColor(style.color);
          const borderRgba = parseColor(style.borderTopColor);
          const borderWidth = parseFloat(style.borderTopWidth);

          if (!bgRgba || bgRgba[3] === 0) {
            issues.push({
              label: `.callout-warn background on ${parentName}`,
              ratio: 1,
              threshold: 1,
              foreground: style.backgroundColor,
              background: parentName,
            });
            continue;
          }
          const effectiveBg = composite(bgRgba, parentBg);
          if (fgRgba) {
            const effectiveFg = composite(fgRgba, effectiveBg);
            const textRatio = contrastRatio(effectiveFg, effectiveBg);
            if (textRatio < 4.5) {
              issues.push({
                label: `.callout-warn text on ${parentName}`,
                ratio: Number(textRatio.toFixed(2)),
                threshold: 4.5,
                foreground: style.color,
                background: `rgb(${effectiveBg.map((v) => Math.round(v)).join(", ")})`,
              });
            }
          }
          if (!borderWidth || !borderRgba || borderRgba[3] === 0) {
            issues.push({
              label: `.callout-warn border on ${parentName}`,
              ratio: 1,
              threshold: 3,
              foreground: `${style.borderTopWidth} ${style.borderTopColor}`,
              background: parentName,
            });
          } else {
            const effectiveBorder = composite(borderRgba, parentBg);
            const borderRatio = contrastRatio(effectiveBorder, parentBg);
            if (borderRatio < 3) {
              issues.push({
                label: `.callout-warn border on ${parentName}`,
                ratio: Number(borderRatio.toFixed(2)),
                threshold: 3,
                foreground: style.borderTopColor,
                background: parentName,
              });
            }
          }
        }

        // 2. Check .tag::before dots (>= 3:1 on both --raised and --surface)
        for (const tone of ["neg", "warn", "pos", "quiet"]) {
          const tag = probe.querySelector(`.tag[data-tone="${tone}"]`)!;
          const beforeStyle = getComputedStyle(tag, "::before");
          const dotRgba = parseColor(beforeStyle.backgroundColor);
          if (!dotRgba) {
            issues.push({
              label: `.tag[data-tone="${tone}"]::before`,
              ratio: 0,
              threshold: 3,
              foreground: beforeStyle.backgroundColor,
              background: "--raised",
            });
            continue;
          }
          const dotRgb = composite(dotRgba, raised);
          const ratioRaised = contrastRatio(dotRgb, raised);
          const ratioSurface = contrastRatio(dotRgb, surface);
          if (ratioRaised < 3) {
            issues.push({
              label: `.tag[data-tone="${tone}"]::before on --raised`,
              ratio: Number(ratioRaised.toFixed(2)),
              threshold: 3,
              foreground: beforeStyle.backgroundColor,
              background: "#f2f2ef",
            });
          }
          if (ratioSurface < 3) {
            issues.push({
              label: `.tag[data-tone="${tone}"]::before on --surface`,
              ratio: Number(ratioSurface.toFixed(2)),
              threshold: 3,
              foreground: beforeStyle.backgroundColor,
              background: "#ffffff",
            });
          }
        }
      } finally {
        probe.remove();
      }

      return issues;
    });

    expect(failures, "semantic token and callout-warn contrast failures").toEqual([]);
  });

  test("AccountManager reset-passcode input exposes accessible label and passes axe on /accounts", async ({
    page,
  }) => {
    await gotoReady(page, "/accounts");

    const resetBtn = page.getByRole("button", { name: "Reset passcode" }).first();
    await expect(resetBtn).toBeVisible();
    await resetBtn.click();

    const passcodeInput = page.getByLabel(/^New passcode for /);
    await expect(passcodeInput).toBeVisible();
    await expect(passcodeInput).toHaveAttribute("type", "password");

    const result = await new AxeBuilder({ page })
      .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
      .analyze();
    const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
  });

  test("prefers-reduced-motion zeroes CSS delays, renders static VoiceDeck bars, and skips audio meter rAF loop", async ({
    page,
  }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });

    // Stub getUserMedia, AudioContext, and SpeechRecognition so startListening() runs end-to-end
    // and track whether audio meter requests microphone or schedules requestAnimationFrame.
    await page.addInitScript(() => {
      const w = window as unknown as {
        __meterGetUserMediaCalls: number;
        __meterAudioCtxCalls: number;
        __rafCallsAfterClick: number;
        __trackingRaf: boolean;
        webkitSpeechRecognition?: unknown;
        SpeechRecognition?: unknown;
      };
      w.__meterGetUserMediaCalls = 0;
      w.__meterAudioCtxCalls = 0;
      w.__rafCallsAfterClick = 0;
      w.__trackingRaf = false;

      const origRaf = window.requestAnimationFrame.bind(window);
      window.requestAnimationFrame = (cb: FrameRequestCallback) => {
        if (w.__trackingRaf) w.__rafCallsAfterClick += 1;
        return origRaf(cb);
      };

      if (navigator.mediaDevices) {
        navigator.mediaDevices.getUserMedia = async () => {
          w.__meterGetUserMediaCalls += 1;
          return { getTracks: () => [{ stop() {} }] } as unknown as MediaStream;
        };
      }

      class MockSpeechRecognition {
        lang = "en-US";
        interimResults = true;
        continuous = false;
        onstart: (() => void) | null = null;
        onend: (() => void) | null = null;
        onerror: ((ev: unknown) => void) | null = null;
        onresult: ((ev: unknown) => void) | null = null;
        start() {
          queueMicrotask(() => this.onstart?.());
        }
        stop() {
          this.onend?.();
        }
        abort() {
          this.onend?.();
        }
      }
      w.SpeechRecognition = MockSpeechRecognition;
      w.webkitSpeechRecognition = MockSpeechRecognition;
    });

    await gotoReady(page, "/ask?previewState=speaking");

    const eqStage = page.locator(".eq-stage");
    await expect(eqStage).toHaveAttribute("data-reduced-motion", "true");

    const motionStyles = await page.evaluate(() => {
      const bars = Array.from(document.querySelectorAll<HTMLElement>(".eq-bar"));
      return bars.slice(0, 10).map((bar) => {
        const cs = getComputedStyle(bar);
        return {
          animationDelay: cs.animationDelay,
          transitionDelay: cs.transitionDelay,
          inlineDelay: bar.style.getPropertyValue("--d").trim(),
        };
      });
    });
    expect(motionStyles.length).toBeGreaterThan(0);
    for (const s of motionStyles) {
      expect(s.animationDelay).toBe("0s");
      expect(s.transitionDelay).toBe("0s");
      expect(s.inlineDelay).toBe("0ms");
    }

    // Start listening in browser mode with reduced motion active: STT should transition to listening,
    // while startAudioLevelMeter skips getUserMedia and requestAnimationFrame polling.
    await gotoReady(page, "/ask");
    const engineSelect = page.getByLabel("Voice provider mode");
    if ((await engineSelect.count()) > 0) {
      await engineSelect.selectOption("browser");
    }

    await page.evaluate(() => {
      const w = window as unknown as { __trackingRaf: boolean; __rafCallsAfterClick: number };
      w.__rafCallsAfterClick = 0;
      w.__trackingRaf = true;
    });

    const pttBtn = page.locator(".ptt-btn");
    await pttBtn.click();
    await expect(pttBtn).toHaveAttribute("data-mode", "listening");
    await page.waitForTimeout(250);

    const meterStats = await page.evaluate(() => {
      const w = window as unknown as {
        __meterGetUserMediaCalls: number;
        __rafCallsAfterClick: number;
      };
      return {
        getUserMediaCalls: w.__meterGetUserMediaCalls,
        rafCalls: w.__rafCallsAfterClick,
      };
    });
    expect(meterStats.getUserMediaCalls).toBe(0);
    expect(meterStats.rafCalls).toBeLessThanOrEqual(2);
  });
});


