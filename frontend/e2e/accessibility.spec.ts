import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

/** Automated WCAG 2.1 A/AA scan of the main screens. Fails on serious or critical violations. */
const PAGES = ["/", "/review", "/dependencies", "/commitments", "/calls", "/brief", "/team"];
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
      const scrollLeft = await region.evaluate((el) => el.scrollLeft);
      expect(scrollLeft).toBeGreaterThan(0);
    }
  });

  test("unlinked account on /me renders an h1 heading", async ({ page }) => {
    await page.goto("/me");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  });
});

