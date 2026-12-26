import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

/** Automated WCAG 2.1/2.2 A/AA scan of the main screens. Fails on serious or critical violations. */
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
    await page.getByRole("button", { name: "Sign out" }).click();
    await page.waitForURL((u) => u.pathname.startsWith("/login"));
    await page.getByRole("button", { name: /Meenakshi Rao/ }).click();
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.waitForURL((u) => !u.pathname.startsWith("/login"));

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
