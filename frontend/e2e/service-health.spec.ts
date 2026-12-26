import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

async function signIn(page: Page, name: string) {
  await page.context().clearCookies();
  await page.goto("/login");
  await page.getByRole("button", { name: new RegExp(name) }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("Integrations service health grid", () => {
  test("renders unified health grid above panels, polls /api/ready, handles 503 degraded states, and moves focus on jump links", async ({
    page,
  }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/integrations");

    const section = page.locator(".health-section");
    await expect(section).toBeVisible();
    await expect(page.locator("#service-health-heading")).toHaveText("Service health");
    await expect(page.getByText("Live feed: Polling fallback (SSE stub)")).toBeVisible();

    // ServiceHealthGrid sits above #mcp-servers
    const gridBox = await section.boundingBox();
    const mcpBox = await page.locator("#mcp-servers").boundingBox();
    expect(gridBox).not.toBeNull();
    expect(mcpBox).not.toBeNull();
    expect(gridBox!.y).toBeLessThan(mcpBox!.y);

    // All 5 service cards are visible for managers with connectors:manage + skills:run
    for (const title of ["Database", "AI service", "Connectors", "MCP servers", "Plugins"]) {
      await expect(page.locator(".health-card-title", { hasText: title })).toBeVisible();
    }

    // Intercept /api/ready with HTTP 503 degraded payload
    await page.route("**/api/ready", async (route) => {
      await route.fulfill({
        status: 503,
        contentType: "application/json",
        body: JSON.stringify({
          status: "degraded",
          checks: { database: "ok", ai_service: "unreachable" },
          mode: "demo",
        }),
      });
    });

    await page.getByRole("button", { name: "Recheck now" }).click();
    await expect(page.locator(".health-badge", { hasText: "Unreachable" })).toBeVisible();
    await expect(page.locator('.health-section [aria-live="polite"]')).toContainText(
      "AI service unreachable",
    );

    // Switch polling interval buttons
    await page.getByRole("button", { name: "60s" }).click();
    await expect(page.getByRole("button", { name: "60s" })).toHaveAttribute("aria-pressed", "true");
    await page.getByRole("button", { name: "Paused" }).click();
    await expect(page.getByRole("button", { name: "Paused" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // Jump links move focus to the corresponding panel
    for (const [label, targetId] of [
      ["Inspect AI skills", "skills"],
      ["Jump to connectors", "connectors"],
      ["Jump to MCP servers", "mcp-servers"],
      ["Jump to plugins", "plugins"],
    ] as const) {
      await page.locator(".health-jump-link", { hasText: label }).click();
      await expect.poll(() => page.evaluate(() => document.activeElement?.id ?? "")).toBe(targetId);
    }

    // WCAG 2.1/2.2 AA axe-core check on /integrations
    const axe = await new AxeBuilder({ page })
      .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
      .analyze();
    const serious = axe.violations.filter(
      (v) => v.impact === "serious" || v.impact === "critical",
    );
    expect(serious).toEqual([]);
  });
});
