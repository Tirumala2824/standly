import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

/** Automated WCAG 2.1/2.2 A/AA scan and keyboard/contrast checks across Verdo screens. */
const VERDO_ROUTES: { path: string; expectedTitle: string }[] = [
  { path: "/", expectedTitle: "Daily Overview | Verdo" },
  { path: "/inventories", expectedTitle: "Emissions Inventories | Verdo" },
  { path: "/batches", expectedTitle: "Credit Batches | Verdo" },
  { path: "/orders", expectedTitle: "B2B Orders | Verdo" },
  { path: "/retirements", expectedTitle: "Retirements | Verdo" },
  { path: "/mrv", expectedTitle: "MRV Rounds | Verdo" },
  { path: "/partners", expectedTitle: "Partner Accounts | Verdo" },
  { path: "/approvals", expectedTitle: "Approvals Queue | Verdo" },
  {
    path: "/evidence/EV-101",
    expectedTitle: "Evidence EV-101 — Q4 2026 Consolidated Emissions Ledger Rollup | Verdo",
  },
  { path: "/audit", expectedTitle: "Audit Log | Verdo" },
  { path: "/ask", expectedTitle: "Ask Desk | Verdo" },
];

type ContrastFailure = {
  label: string;
  ratio: number;
  threshold: number;
  foreground: string;
  background: string;
};

type ContrastResult = {
  checked: number;
  failures: ContrastFailure[];
};

async function measureControlBorders(page: Page, selectors: string[], minRatio = 3): Promise<ContrastResult> {
  return page.evaluate(
    ({ selectors, minRatio }) => {
      type RGBA = [number, number, number, number];

      function parseColor(raw: string): RGBA | null {
        const m = raw.match(/rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+))?\s*\)/i);
        if (!m) return null;
        return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
      }

      function composite(fg: RGBA, bg: [number, number, number]): [number, number, number] {
        const a = fg[3];
        return [fg[0] * a + bg[0] * (1 - a), fg[1] * a + bg[1] * (1 - a), fg[2] * a + bg[2] * (1 - a)];
      }

      function luminance([r, g, b]: [number, number, number]): number {
        const lin = [r, g, b].map((c) => {
          const s = c / 255;
          return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
      }

      function contrastRatio(c1: [number, number, number], c2: [number, number, number]): number {
        const l1 = luminance(c1);
        const l2 = luminance(c2);
        return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
      }

      function effectiveBackground(el: Element | null): [number, number, number] {
        const chain: RGBA[] = [];
        let cur: Element | null = el;
        while (cur) {
          const bg = parseColor(getComputedStyle(cur).backgroundColor);
          if (bg && bg[3] > 0) chain.push(bg);
          if (bg && bg[3] >= 1) break;
          cur = cur.parentElement;
        }
        let rgb: [number, number, number] = [255, 255, 255];
        for (let i = chain.length - 1; i >= 0; i--) {
          rgb = composite(chain[i], rgb);
        }
        return rgb;
      }

      const failures: ContrastFailure[] = [];
      const seen = new Set<Element>();
      let checked = 0;

      for (const sel of selectors) {
        for (const el of document.querySelectorAll(sel)) {
          if (seen.has(el)) continue;
          seen.add(el);
          const style = getComputedStyle(el);
          if (style.display === "none" || style.visibility === "hidden") continue;
          const rect = el.getBoundingClientRect();
          if (rect.width === 0 || rect.height === 0) continue;
          if ("disabled" in el && (el as HTMLButtonElement | HTMLInputElement).disabled) continue;

          const borderWidth = parseFloat(style.borderTopWidth);
          if (!borderWidth) continue;
          const borderRgba = parseColor(style.borderTopColor);
          if (!borderRgba || borderRgba[3] === 0) continue;

          checked += 1;
          const parentBg = effectiveBackground(el.parentElement);
          const opacity = parseFloat(style.opacity || "1");
          const effectiveBorder = composite(
            [borderRgba[0], borderRgba[1], borderRgba[2], borderRgba[3] * opacity],
            parentBg,
          );
          const ratio = contrastRatio(effectiveBorder, parentBg);

          if (ratio < minRatio) {
            const cls = typeof el.className === "string" ? `.${el.className.trim().replace(/\s+/g, ".")}` : "";
            failures.push({
              label: `${el.tagName.toLowerCase()}${cls}`,
              ratio: Number(ratio.toFixed(2)),
              threshold: minRatio,
              foreground: style.borderTopColor,
              background: `rgb(${parentBg.map((v) => Math.round(v)).join(", ")})`,
            });
          }
        }
      }
      return { checked, failures };
    },
    { selectors, minRatio },
  );
}

test.describe("accessibility", () => {
  for (const route of VERDO_ROUTES) {
    test(`no serious violations on ${route.path}`, async ({ page }) => {
      await page.goto(route.path, { waitUntil: "networkidle" });
      const result = await new AxeBuilder({ page })
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
      const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
    });
  }

  test("all Verdo routes have unique descriptive titles and a skip link", async ({ page }) => {
    const titles = new Set<string>();

    for (const route of VERDO_ROUTES) {
      await page.goto(route.path, { waitUntil: "networkidle" });
      await expect(page).toHaveTitle(route.expectedTitle);
      titles.add(await page.title());

      const skipLink = page.locator("body > a.skip-link[href='#main-content']");
      await expect(skipLink).toHaveCount(1);
      await expect(page.locator("main#main-content")).toHaveAttribute("tabindex", "-1");
    }

    expect(titles.size).toBe(VERDO_ROUTES.length);
  });

  test("skip link appears above sticky header on Tab and moves focus to main content", async ({ page }) => {
    await page.goto("/", { waitUntil: "networkidle" });
    await page.keyboard.press("Tab");
    const skipLink = page.locator("a.skip-link");
    await expect(skipLink).toBeFocused();

    const { skipZ, headerZ, skipBox } = await page.evaluate(() => {
      const skip = document.querySelector("a.skip-link") as HTMLElement;
      const header = document.querySelector(".topbar") as HTMLElement;
      return {
        skipZ: Number(getComputedStyle(skip).zIndex),
        headerZ: Number(getComputedStyle(header).zIndex),
        skipBox: skip.getBoundingClientRect(),
      };
    });
    expect(skipZ).toBeGreaterThan(headerZ);
    expect(skipBox.top).toBeGreaterThanOrEqual(0);
    expect(skipBox.height).toBeGreaterThan(20);

    await page.keyboard.press("Enter");
    await expect(page.locator("#main-content")).toBeFocused();
  });

  test("backward keyboard tabbing does not obscure focused elements behind sticky topbar", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 700 });
    await page.goto("/batches", { waitUntil: "networkidle" });

    const scrollPaddingTop = await page.evaluate(() =>
      parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop),
    );
    expect(scrollPaddingTop).toBeGreaterThanOrEqual(72);

    await page.evaluate(() => {
      window.scrollTo(0, document.body.scrollHeight);
      const focusables = Array.from(
        document.querySelectorAll<HTMLElement>(
          "#main-content a[href], #main-content button:not([disabled]), #main-content input:not([disabled])",
        ),
      );
      focusables[focusables.length - 1]?.focus();
    });

    for (let i = 0; i < 12; i++) {
      await page.keyboard.press("Shift+Tab");
      const check = await page.evaluate(() => {
        const el = document.activeElement as HTMLElement | null;
        const main = document.getElementById("main-content");
        const topbar = document.querySelector(".topbar");
        if (!el || !main || !topbar || !main.contains(el)) return { inMain: false, obscured: false };
        const r = el.getBoundingClientRect();
        const h = topbar.getBoundingClientRect();
        const completelyHidden = r.bottom <= h.bottom;
        return { inMain: true, obscured: completelyHidden };
      });
      if (check.inMain) {
        expect(check.obscured).toBe(false);
      }
    }
  });

  test("mobile navigation drawer closes on Escape and restores focus to menu button", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/", { waitUntil: "networkidle" });

    const menuBtn = page.locator("button.menu-btn");
    await expect(menuBtn).toBeVisible();
    await expect(menuBtn).toHaveAttribute("aria-expanded", "false");

    await menuBtn.click();
    await expect(menuBtn).toHaveAttribute("aria-expanded", "true");
    await expect(page.locator("#primary-nav")).toBeVisible();

    await page.keyboard.press("Tab");
    await page.keyboard.press("Escape");

    await expect(menuBtn).toHaveAttribute("aria-expanded", "false");
    await expect(page.locator("header.topbar")).toHaveAttribute("data-menu", "closed");
    await expect(menuBtn).toBeFocused();
  });

  test("WCAG 2.2 SC 2.5.8: non-inline interactive targets are at least 24x24px across routes", async ({ page }) => {
    for (const route of VERDO_ROUTES) {
      await page.goto(route.path, { waitUntil: "networkidle" });
      const undersized = await page.evaluate((currentPath) => {
        const selector =
          'a[href], button, input:not([type="hidden"]), select, textarea, summary, [role="button"], [role="link"]';
        const bad: string[] = [];
        for (const el of Array.from(document.querySelectorAll(selector))) {
          const style = window.getComputedStyle(el);
          if (style.display === "none" || style.visibility === "hidden" || style.opacity === "0") continue;
          const rect = el.getBoundingClientRect();
          if (rect.width === 0 || rect.height === 0) continue;
          const isInlineProseLink =
            el.tagName === "A" &&
            style.display === "inline" &&
            Boolean(el.closest("p")) &&
            !el.classList.contains("evidence-link");
          if (isInlineProseLink) continue;
          if (rect.width < 23.9 || rect.height < 23.9) {
            bad.push(
              `${currentPath}: <${el.tagName.toLowerCase()}> "${(el.textContent || "").trim().slice(0, 40)}" (${rect.width.toFixed(1)}x${rect.height.toFixed(1)})`,
            );
          }
        }
        return bad;
      }, route.path);
      expect(undersized).toEqual([]);
    }
  });

  test("form controls and ghost buttons meet WCAG 2.2 border contrast (>= 3:1)", async ({ page }) => {
    const controlSelectors = [
      'input:not([type="checkbox"]):not([type="radio"]):not([type="hidden"])',
      "select",
      "textarea",
      ".btn-ghost",
    ];
    for (const path of ["/batches", "/approvals", "/ask"]) {
      await page.goto(path, { waitUntil: "networkidle" });
      const { checked, failures } = await measureControlBorders(page, controlSelectors, 3);
      expect(checked, `expected rendered bordered controls on ${path}`).toBeGreaterThan(0);
      expect(failures, `border contrast failures on ${path}`).toEqual([]);
    }
  });
});
