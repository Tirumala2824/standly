import { expect, test, type Page } from "@playwright/test";

async function signInAs(page: Page, name: string) {
  await page.context().clearCookies();
  await page.goto("/login");
  await page.getByRole("button", { name: new RegExp(name) }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("Inline SVG sparklines", () => {
  test("renders sparklines on Today, Calls, Commitments, and Dependencies and omits them on single-day and non-series views", async ({ page }) => {
    await signInAs(page, "Meenakshi Rao");

    // 1. Today dashboard (/): multi-day default (2026-12-18)
    await page.goto("/");
    const kpiCards = page.locator(".kpi-strip .kpi");
    await expect(kpiCards).toHaveCount(6);

    // Updates received (index 0) and Active blockers (index 3) have sparklines
    await expect(kpiCards.nth(0).locator(".sparkline svg[role='img']")).toHaveCount(1);
    await expect(kpiCards.nth(3).locator(".sparkline svg[role='img']")).toHaveCount(1);

    // Needs review (1), Dependency alerts (2), Open commitments (4), Waiting for approval (5) are scalar-only
    for (const idx of [1, 2, 4, 5]) {
      await expect(kpiCards.nth(idx).locator(".sparkline")).toHaveCount(0);
    }

    // Recurring blockers table on / has recurrence sparklines
    const recurringSparklines = page.locator("section[aria-labelledby='recurring-h'] .sparkline svg[role='img']");
    expect(await recurringSparklines.count()).toBeGreaterThan(0);

    // Single-day dataset on / (earliest seeded date: 2026-12-16) omits KPI sparklines cleanly
    await page.goto("/?date=2026-12-16");
    await expect(page.locator(".kpi-strip .sparkline")).toHaveCount(0);

    // 2. Calls (/calls): daily call volume sparkline renders above table (avg duration omits cleanly when duration_seconds is null)
    await page.goto("/calls");
    const callsTrendStrip = page.locator(".trend-strip");
    await expect(callsTrendStrip).toBeVisible();
    await expect(callsTrendStrip.locator(".sparkline svg[role='img']").first()).toHaveAttribute(
      "aria-label",
      /Daily call volume/i,
    );

    // 3. Commitments (/commitments): single-day commitments omit sparklines; adding a second dated event renders progression sparkline alongside intact .commit-steps
    await page.goto("/commitments");
    expect(await page.locator(".commit-row .commit-steps").count()).toBeGreaterThan(0);
    const firstRow = page.locator(".commit-row").first();
    if ((await firstRow.locator(".sparkline svg[role='img']").count()) === 0) {
      await firstRow.getByRole("button", { name: "Wrong match?" }).click();
      await firstRow.getByRole("group", { name: "Correct status" }).getByRole("button").first().click();
    }
    await expect(firstRow.locator(".sparkline svg[role='img']")).toHaveCount(1);
    expect(await firstRow.locator(".commit-steps li").count()).toBeGreaterThanOrEqual(2);

    // 4. Dependencies (/dependencies): recurrence sparklines beside days_reported tag
    await page.goto("/dependencies");
    const depSparklines = page.locator("section[aria-labelledby='rec-h'] .insight-top .sparkline svg[role='img']");
    expect(await depSparklines.count()).toBeGreaterThan(0);

    // 5. Non-series & excluded views render zero sparklines
    for (const route of ["/review", "/team", "/access", "/accounts", "/integrations", "/executive", "/brief", "/ask", "/me"]) {
      await page.goto(route);
      await expect(page.locator(".sparkline")).toHaveCount(0);
    }

    // /login also renders zero sparklines
    await page.context().clearCookies();
    await page.goto("/login");
    await expect(page.locator(".sparkline")).toHaveCount(0);
  });

  test("every rendered sparkline satisfies WCAG AA contrast, accessible labeling, and reduced-motion rules", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await signInAs(page, "Meenakshi Rao");

    for (const route of ["/", "/calls", "/commitments", "/dependencies"]) {
      await page.goto(route);
      if (route === "/commitments") {
        // Ensure at least one commitment has >= 2 distinct event days for contrast/a11y verification
        const existing = await page.locator(".commit-row .sparkline svg").count();
        if (existing === 0) {
          const firstRow = page.locator(".commit-row").first();
          await firstRow.getByRole("button", { name: "Wrong match?" }).click();
          await firstRow.getByRole("button", { name: "Set in progress" }).click();
          await expect(firstRow.locator(".sparkline svg")).toHaveCount(1);
        }
      }
      const report = await page.evaluate(() => {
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
        function effectiveBg(el: Element | null): [number, number, number] {
          const chain: RGBA[] = [];
          let cur: Element | null = el;
          while (cur) {
            const bg = parseColor(getComputedStyle(cur).backgroundColor);
            if (bg && bg[3] > 0) chain.push(bg);
            if (bg && bg[3] >= 1) break;
            cur = cur.parentElement;
          }
          let rgb: [number, number, number] = [255, 255, 255];
          for (let i = chain.length - 1; i >= 0; i--) rgb = composite(chain[i], rgb);
          return rgb;
        }

        const svgs = Array.from(document.querySelectorAll(".sparkline svg"));
        const issues: string[] = [];
        for (const svg of svgs) {
          const role = svg.getAttribute("role");
          const ariaLabel = svg.getAttribute("aria-label")?.trim() ?? "";
          const ariaHidden = svg.getAttribute("aria-hidden");
          if (ariaHidden !== "true" && (role !== "img" || ariaLabel.length < 10)) {
            issues.push(`Invalid accessible label: role=${role}, aria-label=${ariaLabel}`);
          }
          const style = getComputedStyle(svg);
          if (style.animationName !== "none") {
            issues.push(`Unexpected animation under reduced motion: ${style.animationName}`);
          }
          if (style.transitionDuration !== "0s") {
            issues.push(`Unexpected transition under reduced motion: ${style.transitionDuration}`);
          }
          const fg = parseColor(style.color);
          const bg = effectiveBg(svg);
          if (fg) {
            const ratio = contrastRatio(composite(fg, bg), bg);
            if (ratio < 4.5) {
              issues.push(`Low contrast (${ratio.toFixed(2)}:1) on ${ariaLabel}`);
            }
          }
        }
        return { count: svgs.length, issues };
      });

      expect(report.count).toBeGreaterThan(0);
      expect(report.issues).toEqual([]);
    }
  });
});
