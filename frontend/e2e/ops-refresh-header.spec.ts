import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

const OPS_ROUTES = ["/", "/calls", "/review", "/dependencies", "/integrations"] as const;
const EXCLUDED_ROUTES = ["/brief", "/executive", "/commitments"] as const;

async function signInAsAdmin(page: Page) {
  await page.context().clearCookies();
  await page.goto("/login");
  await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("OpsRefreshHeader and SSE feed stub", () => {
  test.beforeEach(async ({ page }) => {
    await signInAsAdmin(page);
  });

  for (const route of OPS_ROUTES) {
    test(`renders refresh header and feed stub on operations route ${route}`, async ({ page }) => {
      await page.goto(route);

      const bar = page.locator("section.ops-refresh-bar");
      await expect(bar).toBeVisible();
      await expect(bar).toHaveAttribute("data-feed-mode", "stub");
      await expect(bar).toHaveAttribute("data-ops-route", route);

      await expect(bar.locator(".ops-feed-badge")).toContainText(/Feed stub/);
      await expect(bar.locator("time.ops-refresh-time")).toHaveText(/^Updated \d{2}:\d{2}:\d{2}$/);

      const intervalGroup = bar.getByRole("group", { name: "Auto-refresh interval" });
      await expect(intervalGroup.getByRole("button", { name: "Off" })).toHaveAttribute("aria-pressed", "true");
      await expect(intervalGroup.getByRole("button", { name: "15s" })).toHaveAttribute("aria-pressed", "false");
      await expect(intervalGroup.getByRole("button", { name: "30s" })).toHaveAttribute("aria-pressed", "false");
      await expect(intervalGroup.getByRole("button", { name: "60s" })).toHaveAttribute("aria-pressed", "false");

      await expect(bar.getByRole("button", { name: "Pause" })).toBeVisible();
      await expect(bar.getByRole("button", { name: "Refresh now" })).toBeVisible();

      const axe = await new AxeBuilder({ page })
        .include("section.ops-refresh-bar")
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
      const serious = axe.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(serious.map((v) => `${v.id}: ${v.help}`)).toEqual([]);
    });
  }

  for (const route of EXCLUDED_ROUTES) {
    test(`omits refresh header and feed stub on excluded route ${route}`, async ({ page }) => {
      await page.goto(route);
      await expect(page.locator("section.ops-refresh-bar")).toHaveCount(0);
      await expect(page.locator('[data-feed-mode="stub"]')).toHaveCount(0);
    });
  }

  test("Refresh now calls same-origin /api/health, updates timestamp, and announces politely", async ({ page }) => {
    const healthRequests: string[] = [];
    page.on("request", (req) => {
      if (req.url().includes("/api/health")) {
        healthRequests.push(req.url());
      }
    });

    await page.goto("/");
    const bar = page.locator("section.ops-refresh-bar");
    await expect(bar).toBeVisible();

    await bar.getByRole("button", { name: "Refresh now" }).click();

    const status = bar.locator('[role="status"][aria-live="polite"][aria-atomic="true"]');
    await expect(status).toContainText(/^Refreshed at \d{2}:\d{2}:\d{2}$/, { timeout: 10_000 });
    expect(healthRequests.length).toBeGreaterThanOrEqual(1);
    expect(healthRequests.every((u) => new URL(u).pathname === "/api/health")).toBe(true);
  });

  test("surfaces inline error via aria-live=assertive when /api/health fails without clearing page data", async ({
    page,
  }) => {
    await page.goto("/");
    await expect(page.locator(".kpi-strip")).toBeVisible();

    await page.route("**/api/health", (route) =>
      route.fulfill({ status: 503, contentType: "application/json", body: JSON.stringify({ detail: "unavailable" }) }),
    );

    const bar = page.locator("section.ops-refresh-bar");
    await bar.getByRole("button", { name: "Refresh now" }).click();

    const alert = bar.locator('[role="alert"][aria-live="assertive"][aria-atomic="true"]');
    await expect(alert).toContainText(/health check returned 503/i, { timeout: 10_000 });
    await expect(bar.locator(".ops-feed-badge")).toContainText("Feed stub · offline");
    await expect(page.locator(".kpi-strip")).toBeVisible();
  });

  test("interval selection persists in sessionStorage, Pause/Resume toggles state, and tab visibility pauses timers", async ({
    page,
  }) => {
    await page.goto("/");
    const bar = page.locator("section.ops-refresh-bar");

    await bar.getByRole("button", { name: "30s" }).click();
    await expect(bar.getByRole("button", { name: "30s" })).toHaveAttribute("aria-pressed", "true");
    await expect(bar.locator(".ops-feed-badge")).toContainText("Feed stub · polling");

    // Verify sessionStorage persistence across reload.
    await page.reload();
    await expect(bar.getByRole("button", { name: "30s" })).toHaveAttribute("aria-pressed", "true");
    await expect(bar.locator(".ops-feed-badge")).toContainText("Feed stub · polling");

    // Pause stops scheduled refreshes and announces politely.
    await bar.getByRole("button", { name: "Pause" }).click();
    await expect(bar.getByRole("button", { name: "Resume" })).toHaveAttribute("aria-pressed", "true");
    await expect(bar.locator(".ops-feed-badge")).toContainText("Feed stub · paused");
    await expect(bar.locator('[role="status"][aria-live="polite"]')).toHaveText("Auto-refresh paused");

    // Resume restores polling and announces politely.
    await bar.getByRole("button", { name: "Resume" }).click();
    await expect(bar.getByRole("button", { name: "Pause" })).toHaveAttribute("aria-pressed", "false");
    await expect(bar.locator(".ops-feed-badge")).toContainText("Feed stub · polling");
    await expect(bar.locator('[role="status"][aria-live="polite"]')).toHaveText("Auto-refresh resumed");

    // Simulate browser tab becoming hidden and then visible again.
    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, value: true });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await expect(bar.locator(".ops-feed-badge")).toContainText("Feed stub · tab paused");

    await page.evaluate(() => {
      Object.defineProperty(document, "hidden", { configurable: true, value: false });
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await expect(bar.locator(".ops-feed-badge")).toContainText("Feed stub · polling");
  });

  test("keyboard focus outlines and prefers-reduced-motion compliance", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.goto("/");

    const bar = page.locator("section.ops-refresh-bar");
    await bar.getByRole("button", { name: "30s" }).click();

    const dotAnimation = await bar
      .locator(".ops-feed-dot")
      .evaluate((el) => window.getComputedStyle(el).animationName);
    expect(dotAnimation).toBe("none");

    // Tab through every interactive control inside the refresh header and verify visible focus outline.
    const buttons = bar.locator("button");
    const count = await buttons.count();
    expect(count).toBe(6); // Off, 15s, 30s, 60s, Pause, Refresh now

    await buttons.first().focus();
    // Move via keyboard so :focus-visible is active.
    await page.keyboard.press("Tab");
    for (let i = 1; i < count; i++) {
      const btn = buttons.nth(i);
      await expect(btn).toBeFocused();
      const outline = await btn.evaluate((el) => {
        const s = window.getComputedStyle(el);
        return { style: s.outlineStyle, width: s.outlineWidth };
      });
      expect(outline.style).not.toBe("none");
      expect(parseFloat(outline.width)).toBeGreaterThanOrEqual(2);
      if (i < count - 1) {
        await page.keyboard.press("Tab");
      }
    }
  });
});
