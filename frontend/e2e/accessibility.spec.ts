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
