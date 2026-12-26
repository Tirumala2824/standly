import fs from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";

const PRODUCT_CSS_PATH = path.resolve(__dirname, "../app/product.css");

async function signInAsAdmin(page: Page) {
  await page.goto("/login");
  await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

async function assertNumCellsInTable(
  page: Page,
  tableSelector: string,
  expectedNumHeaders: string[],
) {
  const result = await page.evaluate(
    ({ tableSelector, expectedNumHeaders }) => {
      const table = document.querySelector(tableSelector);
      if (!table) {
        return { found: false as const, headerLabels: [] as string[], mismatches: [] as string[] };
      }

      const ths = Array.from(table.querySelectorAll("thead th"));
      const numHeaderIndices: number[] = [];
      const numHeaderLabels: string[] = [];
      const mismatches: string[] = [];

      ths.forEach((th, idx) => {
        if (th.classList.contains("num")) {
          numHeaderIndices.push(idx);
          const label = th.textContent?.trim() ?? "";
          numHeaderLabels.push(label);
          const style = getComputedStyle(th);
          if (style.textAlign !== "right") {
            mismatches.push(`th "${label}" textAlign=${style.textAlign}`);
          }
          if (style.fontVariantNumeric !== "tabular-nums") {
            mismatches.push(`th "${label}" fontVariantNumeric=${style.fontVariantNumeric}`);
          }
        }
      });

      const rows = Array.from(table.querySelectorAll("tbody tr"));
      rows.forEach((row, rIdx) => {
        const tds = Array.from(row.querySelectorAll("td"));
        for (const colIdx of numHeaderIndices) {
          const td = tds[colIdx];
          if (!td) {
            mismatches.push(`row ${rIdx} missing td at col ${colIdx}`);
            continue;
          }
          if (!td.classList.contains("num")) {
            mismatches.push(`row ${rIdx} col ${colIdx} missing .num class`);
          }
          const style = getComputedStyle(td);
          if (style.textAlign !== "right") {
            mismatches.push(`row ${rIdx} col ${colIdx} textAlign=${style.textAlign}`);
          }
          if (style.fontVariantNumeric !== "tabular-nums") {
            mismatches.push(`row ${rIdx} col ${colIdx} fontVariantNumeric=${style.fontVariantNumeric}`);
          }
        }
      });

      return {
        found: true as const,
        rowCount: rows.length,
        headerLabels: numHeaderLabels,
        expectedNumHeaders,
        mismatches,
      };
    },
    { tableSelector, expectedNumHeaders },
  );

  expect(result.found, `Expected table ${tableSelector} to exist`).toBe(true);
  if (!result.found) return;
  expect(result.headerLabels).toEqual(expectedNumHeaders);
  expect(result.rowCount).toBeGreaterThan(0);
  expect(result.mismatches).toEqual([]);
}

test.describe("CSS font shorthands and numeric column alignment", () => {
  test("product.css has no non-inherit font: shorthand declarations", () => {
    const css = fs.readFileSync(PRODUCT_CSS_PATH, "utf8");
    // Strip block comments before scanning declarations.
    const stripped = css.replace(/\/\*[\s\S]*?\*\//g, "");
    const fontShorthands = [...stripped.matchAll(/(?:^|[;{\s])font\s*:\s*([^;{}]+);/g)].map(
      (m) => m[1].trim(),
    );

    const nonInherit = fontShorthands.filter((value) => value !== "inherit");
    expect(nonInherit).toEqual([]);
    expect(fontShorthands).toEqual(["inherit", "inherit", "inherit"]);
  });

  test("dashboard KPI values and recurring blockers table use tabular-nums and right alignment", async ({ page }) => {
    await signInAsAdmin(page);
    await page.goto("/");

    const kpiResults = await page.locator(".kpi-value").evaluateAll((els) =>
      els.map((el) => ({
        text: el.textContent?.trim() ?? "",
        fontVariantNumeric: getComputedStyle(el).fontVariantNumeric,
      })),
    );

    expect(kpiResults).toHaveLength(6);
    for (const kpi of kpiResults) {
      expect(kpi.fontVariantNumeric, `KPI "${kpi.text}" should inherit tabular-nums`).toBe("tabular-nums");
    }

    await assertNumCellsInTable(page, 'table[aria-labelledby="recurring-h"]', ["Days", "Since"]);
  });

  test("calls table right-aligns Call, Duration, and Day with tabular-nums and preserves ActionLink target size", async ({
    page,
  }) => {
    await signInAsAdmin(page);
    await page.goto("/calls");

    await assertNumCellsInTable(page, 'div[aria-label="Standup calls"] table', ["Call", "Duration", "Day"]);

    const firstCallLink = page.locator('div[aria-label="Standup calls"] tbody td.mono.num a.action-link').first();
    await expect(firstCallLink).toBeVisible();
    const box = await firstCallLink.boundingBox();
    expect(box).not.toBeNull();
    expect(box!.width).toBeGreaterThanOrEqual(24);
    expect(box!.height).toBeGreaterThanOrEqual(24);

    // Focus the link and ensure its bounding box stays inside the scrollable region (not clipped).
    await firstCallLink.focus();
    await expect(firstCallLink).toBeFocused();
    const scrollBox = await page.locator('div[aria-label="Standup calls"]').boundingBox();
    expect(scrollBox).not.toBeNull();
    expect(box!.x).toBeGreaterThanOrEqual(scrollBox!.x);
    expect(box!.x + box!.width).toBeLessThanOrEqual(scrollBox!.x + scrollBox!.width);
  });

  test("review page uses tabular-nums and configures Review outcomes numeric columns with .num", async ({ page }) => {
    await signInAsAdmin(page);
    await page.goto("/review");

    // Verify operational typography on /review inherits tabular-nums (not reset by font shorthands).
    const typoChecks = await page
      .locator(".page-head .eyebrow, .panel-head .count, .quote-meta, .new-chip")
      .evaluateAll((els) =>
        els.map((el) => ({
          cls: el.className,
          fontVariantNumeric: getComputedStyle(el).fontVariantNumeric,
        })),
      );
    expect(typoChecks.length).toBeGreaterThan(0);
    for (const item of typoChecks) {
      expect(item.fontVariantNumeric, `.${item.cls} should inherit tabular-nums`).toBe("tabular-nums");
    }

    // If /api/quality returns by_kind rows, assert computed alignment and tabular-nums on the live table.
    const outcomesTable = page.locator('table[aria-labelledby="review-outcomes-h"]');
    if ((await outcomesTable.count()) > 0) {
      await assertNumCellsInTable(page, 'table[aria-labelledby="review-outcomes-h"]', [
        "Reviewed",
        "Accepted",
        "Dismissed",
      ]);
    } else {
      // backend-rs /api/quality returns empty by_kind in demo mode; verify the table markup and CSS rules directly.
      const reviewSource = fs.readFileSync(path.resolve(__dirname, "../app/review/page.tsx"), "utf8");
      expect(reviewSource).toContain('{ label: "Reviewed", className: "num" }');
      expect(reviewSource).toContain('{ label: "Accepted", className: "num" }');
      expect(reviewSource).toContain('{ label: "Dismissed", className: "num" }');
      expect(reviewSource).toContain('<td className="mono num">{k.reviewed}</td>');
      expect(reviewSource).toContain('<td className="mono num">{k.accepted}</td>');
      expect(reviewSource).toContain('<td className="mono num">{k.dismissed}</td>');

      const computedNumRule = await page.evaluate(() => {
        const table = document.createElement("table");
        table.innerHTML =
          '<thead><tr><th class="num">Reviewed</th></tr></thead><tbody><tr><td class="mono num">12</td></tr></tbody>';
        document.body.appendChild(table);
        const thStyle = getComputedStyle(table.querySelector("th.num")!);
        const tdStyle = getComputedStyle(table.querySelector("td.num")!);
        const res = {
          thAlign: thStyle.textAlign,
          thNum: thStyle.fontVariantNumeric,
          tdAlign: tdStyle.textAlign,
          tdNum: tdStyle.fontVariantNumeric,
        };
        table.remove();
        return res;
      });
      expect(computedNumRule).toEqual({
        thAlign: "right",
        thNum: "tabular-nums",
        tdAlign: "right",
        tdNum: "tabular-nums",
      });
    }
  });
});
