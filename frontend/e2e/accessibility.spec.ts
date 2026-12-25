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
      const result = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"]).analyze();
      const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
    });
  }

  test("VoiceDeck accessible name, focus outline, and live region on /ask", async ({ page }) => {
    await page.goto("/ask");

    // 1. Label in Name: .deck-read-btn accessible name starts with visible label and hides <kbd>.
    const readBtn = page.locator(".deck-read-btn");
    await expect(readBtn).toBeVisible();
    await expect(readBtn).toHaveAccessibleName("Read aloud brief");
    await expect(readBtn.locator("kbd")).toHaveAttribute("aria-hidden", "true");

    // 2. Focus Visible & Non-text Contrast: keyboard focus shows high-contrast lime outline.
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

    // 3. Discrete status live region in idle state.
    const status = page.locator(".deck-status");
    await expect(status).toHaveAttribute("role", "status");
    await expect(status).toHaveAttribute("aria-live", "polite");
    await expect(status).toHaveAttribute("aria-atomic", "true");
    await expect(status).toHaveText("Standby");

    // 4. Listening state keeps live region and eq-stage discrete while percentage is aria-hidden.
    await page.goto("/ask?previewState=listening");
    await expect(status).toHaveText("Listening");
    await expect(status).not.toContainText("%");
    const levelReadout = page.locator(".deck-level");
    await expect(levelReadout).toHaveAttribute("aria-hidden", "true");
    await expect(levelReadout).toContainText("%");
    await expect(page.locator(".eq-stage")).toHaveAttribute("aria-label", "Voice line: Listening");

    // 5. Speaking state aligns accessible name with visible "Stop" label.
    await page.goto("/ask?previewState=speaking");
    await expect(readBtn).toHaveAccessibleName("Stop audio");
    await expect(readBtn).toContainText("Stop");
    await expect(status).toHaveText("Speaking");
  });
});
