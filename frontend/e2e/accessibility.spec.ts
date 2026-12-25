import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

/** Automated WCAG 2.1 A/AA scan of the main screens. Fails on serious or critical violations. */
const PAGES = ["/", "/review", "/dependencies", "/commitments", "/calls", "/brief", "/team"];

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
