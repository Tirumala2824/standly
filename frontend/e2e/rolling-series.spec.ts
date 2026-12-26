import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import {
  bucketCallRecords,
  bucketTimelineEvents,
  buildRollingAriaLabel,
} from "../lib/rollingSeries";
import type { CallRecord, TimelineEvent } from "../lib/types";

async function signInAsAdmin(page: Page) {
  await page.goto("/login");
  await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("rollingSeries bucketing logic", () => {
  test("buckets TimelineEvent[] by hour and type without fabricating missing hours", () => {
    expect(bucketTimelineEvents([]).buckets).toHaveLength(0);

    const singleHour: TimelineEvent[] = [
      { type: "update", at: "2026-12-18 09:10:00", employee: "A", text: "ok" },
      { type: "promise", at: "2026-12-18 09:45:00", employee: "B", text: "eta" },
    ];
    expect(bucketTimelineEvents(singleHour).buckets).toHaveLength(1);

    const multiHour: TimelineEvent[] = [
      { type: "update", at: "2026-12-18T09:10:00Z", employee: "A", text: "u1" },
      { type: "commitment", at: "2026-12-18T09:20:00Z", employee: "B", text: "c1" },
      { type: "promise", at: "2026-12-18T11:05:00Z", employee: "C", text: "p1" },
    ];
    const series = bucketTimelineEvents(multiHour);
    expect(series.buckets.map((b) => b.label)).toEqual(["09:00", "11:00"]);
    expect(series.buckets[0].counts).toEqual({ update: 1, commitment: 1, promise: 0 });
    expect(series.buckets[1].counts).toEqual({ update: 0, commitment: 0, promise: 1 });
    expect(buildRollingAriaLabel("Hourly cadence", "events", series)).toContain(
      "09:00 to 11:00 across 2 hour buckets: 3 events total",
    );
  });

  test("buckets CallRecord[] by completed/failed status and average duration with call_date fallback", () => {
    const calls: CallRecord[] = [
      {
        id: 1,
        employee_id: 1,
        employee_name: "A",
        status: "completed",
        source: "live",
        is_simulated: false,
        call_date: "2026-12-17",
        duration_seconds: 120,
        processing_status: "processed",
        created_at: "2026-12-17 09:00:00",
        has_transcript: true,
      },
      {
        id: 2,
        employee_id: 2,
        employee_name: "B",
        status: "failed",
        source: "live",
        is_simulated: false,
        call_date: "2026-12-17",
        duration_seconds: 20,
        processing_status: "failed",
        created_at: "2026-12-17 09:30:00",
        has_transcript: false,
      },
      {
        id: 3,
        employee_id: 3,
        employee_name: "C",
        status: "completed",
        source: "live",
        is_simulated: false,
        call_date: "2026-12-18",
        duration_seconds: 180,
        processing_status: "processed",
        created_at: "2026-12-18 10:00:00",
        has_transcript: true,
      },
    ];
    const series = bucketCallRecords(calls);
    expect(series.buckets).toHaveLength(2);
    expect(series.buckets[0].counts.completed).toBe(1);
    expect(series.buckets[0].counts.failed).toBe(1);
    expect(series.buckets[0].avgDurationSeconds).toBe(70);
    expect(series.buckets[1].avgDurationSeconds).toBe(180);
    expect(series.hasDurationSeries).toBe(true);
    expect(series.overallAvgDurationSeconds).toBe(107);
    expect(buildRollingAriaLabel("Rolling call activity", "calls", series)).toContain(
      "3 calls total (2 completed, 1 failed), peak 2 in 17 Dec, average duration 107s",
    );

    // Bulk-seeded rows sharing one created_at fall back to distinct call_date buckets
    const seeded: CallRecord[] = [
      {
        id: 10,
        employee_id: 1,
        employee_name: "A",
        status: "completed",
        source: "seed",
        is_simulated: false,
        call_date: "2026-12-16",
        duration_seconds: null,
        processing_status: "processed",
        created_at: "2026-12-26 16:00:00",
        has_transcript: false,
      },
      {
        id: 11,
        employee_id: 2,
        employee_name: "B",
        status: "completed",
        source: "seed",
        is_simulated: false,
        call_date: "2026-12-18",
        duration_seconds: null,
        processing_status: "processed",
        created_at: "2026-12-26 16:00:00",
        has_transcript: false,
      },
    ];
    const seededSeries = bucketCallRecords(seeded);
    expect(seededSeries.buckets.map((b) => b.label)).toEqual(["16 Dec", "18 Dec"]);
    expect(seededSeries.hasDurationSeries).toBe(false);
  });
});

test.describe("rolling time-series strips", () => {
  test.beforeEach(async ({ page }) => {
    await signInAsAdmin(page);
  });

  test("/calls renders inline SVG rolling strip, paired sr-only table, filter updates, and passes axe-core", async ({
    page,
  }) => {
    const sseRequests: string[] = [];
    page.on("request", (req) => {
      if (req.url().includes("/stream")) sseRequests.push(req.url());
    });

    await page.goto("/calls", { waitUntil: "networkidle" });

    const strip = page.locator('[data-rolling-strip="true"]');
    await expect(strip).toHaveCount(1);
    await expect(strip).toBeVisible();
    await expect(strip).toHaveAttribute("data-stream-status", "standby");
    await expect(strip.locator(".rolling-strip-feed")).toHaveText("Live feed: standby");

    // Seeded history spans multiple days -> SVG strip renders with >= 2 buckets
    const bucketCount = Number(await strip.getAttribute("data-bucket-count"));
    expect(bucketCount).toBeGreaterThanOrEqual(2);

    const svg = strip.locator('svg[role="img"]');
    await expect(svg).toBeVisible();
    const ariaLabel = await svg.getAttribute("aria-label");
    expect(ariaLabel).toMatch(/Rolling call activity from .+ to .+ across \d+ (day|hour) buckets: \d+ calls total/);

    const bars = svg.locator("rect.rolling-strip-bar");
    expect(await bars.count()).toBeGreaterThanOrEqual(2);

    // Paired visually-hidden semantic HTML table with exact bucket values
    const srTable = strip.locator("table.sr-only");
    await expect(srTable).toHaveCount(1);
    expect(await srTable.locator("tbody tr").count()).toBe(bucketCount);
    await expect(srTable.locator("thead th", { hasText: "Completed" })).toHaveCount(1);
    await expect(srTable.locator("thead th", { hasText: "Failed" })).toHaveCount(1);
    await expect(srTable.locator("thead th", { hasText: "Avg duration" })).toHaveCount(1);

    // Zero live SSE connections opened by default
    expect(sseRequests).toEqual([]);

    // Switching to Live filter (0 live calls in demo) shows explicit insufficient-data state
    const liveTab = page.getByRole("navigation", { name: "Filter by source" }).locator('a[href="/calls?source=live"]');
    await liveTab.click();
    await page.waitForURL(/\/calls\?source=live/);

    const filteredStrip = page.locator('[data-rolling-strip="true"]');
    await expect(filteredStrip).toBeVisible();
    await expect(filteredStrip.locator('[data-insufficient-data="true"]')).toBeVisible();
    await expect(filteredStrip.locator('[data-insufficient-data="true"]')).toContainText(
      "at least two distinct time buckets",
    );
    await expect(filteredStrip.locator('svg[role="img"]')).toHaveCount(0);

    // Return to All and verify axe-core accessibility (zero serious/critical or contrast violations)
    await page.goto("/calls", { waitUntil: "networkidle" });
    const axe = await new AxeBuilder({ page })
      .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
      .analyze();
    const serious = axe.violations.filter(
      (v) => v.impact === "serious" || v.impact === "critical" || v.id === "color-contrast",
    );
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
  });

  test("/ renders rolling strip inside Today's timeline panel and passes axe-core", async ({ page }) => {
    const sseRequests: string[] = [];
    page.on("request", (req) => {
      if (req.url().includes("/stream")) sseRequests.push(req.url());
    });

    await page.goto("/", { waitUntil: "networkidle" });

    const timelinePanel = page.locator('section.panel[aria-labelledby="timeline-h"]');
    const strip = timelinePanel.locator('[data-rolling-strip="true"]');
    await expect(strip).toHaveCount(1);
    await expect(strip).toBeVisible();
    await expect(strip).toHaveAttribute("data-stream-status", "standby");
    await expect(strip.locator(".rolling-strip-feed")).toHaveText("Live feed: standby");

    const bucketCount = Number(await strip.getAttribute("data-bucket-count"));
    if (bucketCount >= 2) {
      await expect(strip.locator('svg[role="img"]')).toBeVisible();
      await expect(strip.locator("table.sr-only tbody tr")).toHaveCount(bucketCount);
    } else {
      await expect(strip.locator('[data-insufficient-data="true"]')).toBeVisible();
      await expect(strip.locator('svg[role="img"]')).toHaveCount(0);
    }

    expect(sseRequests).toEqual([]);

    const axe = await new AxeBuilder({ page })
      .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
      .analyze();
    const serious = axe.violations.filter(
      (v) => v.impact === "serious" || v.impact === "critical" || v.id === "color-contrast",
    );
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
  });

  test("prefers-reduced-motion disables SVG bar transitions", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.goto("/calls", { waitUntil: "networkidle" });

    const firstBar = page.locator("rect.rolling-strip-bar").first();
    await expect(firstBar).toBeVisible();

    const transition = await firstBar.evaluate((el) => {
      const style = window.getComputedStyle(el);
      return {
        property: style.transitionProperty,
        duration: style.transitionDuration,
      };
    });
    expect(transition.property === "none" || transition.duration === "0s" || transition.duration === "0.001s").toBe(
      true,
    );
  });

  test("/brief, /executive, and /commitments remain without rolling strips", async ({ page }) => {
    for (const path of ["/brief", "/executive", "/commitments"]) {
      await page.goto(path, { waitUntil: "networkidle" });
      await expect(page.locator('[data-rolling-strip="true"]')).toHaveCount(0);
    }
  });
});
