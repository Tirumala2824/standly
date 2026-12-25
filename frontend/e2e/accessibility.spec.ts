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
});
