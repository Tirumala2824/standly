import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

async function signInAs(page: Page, name: string) {
  await page.context().clearCookies();
  await page.goto("/login");
  await page.getByRole("button", { name: new RegExp(name) }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("sortable operational tables and inventory migrations", () => {
  test.beforeEach(async ({ page }) => {
    await signInAs(page, "Meenakshi Rao");
  });

  test("operational tables support mouse and keyboard sorting with valid aria-sort", async ({ page }) => {
    const routes = [
      { path: "/commitments", colName: "Engineer" },
      { path: "/calls", colName: "Duration" },
      { path: "/", colName: "Days" },
      { path: "/dependencies", colName: "Days" },
      { path: "/access", colName: "Tier" },
      { path: "/team", colName: "Name" },
      { path: "/accounts", colName: "Account" },
      { path: "/integrations", colName: "Skill" },
    ];

    for (const { path, colName } of routes) {
      await page.goto(path, { waitUntil: "networkidle" });
      const sortBtn = page.locator(".table-compact thead th button.sort-btn", { hasText: colName }).first();
      await expect(sortBtn, `Expected sortable header "${colName}" on ${path}`).toBeVisible();

      const th = sortBtn.locator("xpath=ancestor::th[1]");
      const initialSort = await th.getAttribute("aria-sort");
      expect(["none", "ascending", "descending"]).toContain(initialSort);

      // Mouse click toggles sort direction
      await sortBtn.click();
      const afterClick = await th.getAttribute("aria-sort");
      expect(["ascending", "descending"]).toContain(afterClick);
      if (initialSort === "ascending") expect(afterClick).toBe("descending");
      if (initialSort === "descending") expect(afterClick).toBe("ascending");

      // Keyboard Enter toggles direction again
      await sortBtn.focus();
      await expect(sortBtn).toBeFocused();
      await page.keyboard.press("Enter");
      const afterKey = await th.getAttribute("aria-sort");
      expect(afterKey).toBe(afterClick === "ascending" ? "descending" : "ascending");
    }
  });

  test("single-line compact operational rows render at 32px to 36px height with 32px sticky header", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/commitments", { waitUntil: "networkidle" });

    const metrics = await page.evaluate(() => {
      const th = document.querySelector(".table-compact thead th");
      const rows = Array.from(document.querySelectorAll(".table-compact tbody tr:not(.table-expanded-row)")).filter(
        (r) => !r.querySelector(".explain"),
      );
      const heights = rows.slice(0, 10).map((r) => Math.round(r.getBoundingClientRect().height));
      const thStyle = th ? getComputedStyle(th) : null;
      return {
        thHeight: th ? Math.round(th.getBoundingClientRect().height) : 0,
        thPosition: thStyle?.position ?? "",
        rowHeights: heights,
      };
    });

    expect(metrics.thPosition).toBe("sticky");
    expect(metrics.thHeight).toBeGreaterThanOrEqual(30);
    expect(metrics.thHeight).toBeLessThanOrEqual(34);
    expect(metrics.rowHeights.length).toBeGreaterThan(0);
    for (const h of metrics.rowHeights) {
      expect(h, `Expected single-line row height 32–36px, got ${h}px`).toBeGreaterThanOrEqual(32);
      expect(h, `Expected single-line row height 32–36px, got ${h}px`).toBeLessThanOrEqual(36);
    }
  });

  test("/dependencies recurring blockers expand evidence quotes and advisory resolution", async ({ page }) => {
    await page.goto("/dependencies", { waitUntil: "networkidle" });
    const evidenceBtn = page.locator(".table-compact tbody button[aria-expanded]").first();
    await expect(evidenceBtn).toBeVisible();
    await expect(evidenceBtn).toHaveAttribute("aria-expanded", "false");

    await evidenceBtn.click();
    await expect(evidenceBtn).toHaveAttribute("aria-expanded", "true");
    await expect(page.locator(".table-expanded-row .quote-list").first()).toBeVisible();
    await expect(page.locator(".table-expanded-row .next-step").first()).toContainText("Possible resolution:");
  });

  test("/executive tables remain excluded from compact sortable restyling", async ({ page }) => {
    await page.goto("/executive", { waitUntil: "networkidle" });
    await expect(page.locator("main table").first()).toBeVisible();
    await expect(page.locator(".table-compact")).toHaveCount(0);
    await expect(page.locator("thead th[aria-sort]")).toHaveCount(0);
    await expect(page.locator("thead button.sort-btn")).toHaveCount(0);
  });

  test("migrated routes pass WCAG AA axe checks", async ({ page }) => {
    for (const path of ["/commitments", "/dependencies", "/accounts", "/integrations", "/calls", "/access", "/team"]) {
      await page.goto(path, { waitUntil: "networkidle" });
      const result = await new AxeBuilder({ page })
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
      const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(serious.map((v) => `${path} ${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
    }
  });
});
