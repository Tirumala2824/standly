import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  buildHeatmapData,
  formatCellSummary,
  parseOperationalTimestamp,
} from "../heatmap";
import type { CallRecord, Employee, TimelineEvent, UpdateRow } from "../types";

function makeCall(overrides: Partial<CallRecord> = {}): CallRecord {
  return {
    id: 1,
    employee_id: 1,
    employee_name: "Rahul Mehta",
    execution_id: "exec-1",
    status: "completed",
    source: "live",
    is_simulated: false,
    call_date: "2026-12-18",
    duration_seconds: 95,
    processing_status: "processed",
    created_at: "2026-12-18 10:15:00",
    has_transcript: true,
    ...overrides,
  };
}

function makeUpdate(overrides: Partial<UpdateRow> = {}): UpdateRow {
  return {
    id: 10,
    employee_id: 1,
    call_id: 1,
    call_source: "live",
    employee_name: "Rahul Mehta",
    update_date: "2026-12-18",
    previous_commitment_status: "completed",
    blockers: [],
    dependencies: [],
    uncertain_dependencies: [],
    extraction_method: "rules",
    corrected: false,
    created_at: "2026-12-18 10:20:00",
    ...overrides,
  };
}

function makeEmployee(overrides: Partial<Employee> = {}): Employee {
  return {
    id: 1,
    team_id: 1,
    name: "Rahul Mehta",
    phone: "+91-XXXXX-0001",
    role: "Engineer",
    team: "Core Platform",
    consent: true,
    calling_window_start: "09:00",
    calling_window_end: "12:00",
    timezone: "Asia/Kolkata",
    language: "en",
    skipping_today: false,
    created_at: "2026-12-01 09:00:00",
    ...overrides,
  };
}

describe("parseOperationalTimestamp", () => {
  it("parses naive local timestamps without shifting clock", () => {
    const parsed = parseOperationalTimestamp("2026-12-18 10:15:00");
    assert.deepEqual(parsed, {
      dateStr: "2026-12-18",
      dayIndex: 4, // Friday
      hour: 10,
    });
  });

  it("converts UTC timestamps to IST", () => {
    const parsed = parseOperationalTimestamp("2026-12-18T04:45:00Z");
    assert.deepEqual(parsed, {
      dateStr: "2026-12-18",
      dayIndex: 4,
      hour: 10,
    });
  });

  it("returns null for missing or malformed timestamps instead of fabricating", () => {
    assert.equal(parseOperationalTimestamp(null), null);
    assert.equal(parseOperationalTimestamp(""), null);
    assert.equal(parseOperationalTimestamp("not-a-date"), null);
  });
});

describe("buildHeatmapData", () => {
  const anchorDate = "2026-12-18"; // Friday

  it("aggregates calls by day/hour and preserves live, simulated, and seed counts", () => {
    const calls: CallRecord[] = [
      makeCall({ id: 1, source: "live", created_at: "2026-12-18 10:05:00" }),
      makeCall({ id: 2, source: "simulated", is_simulated: true, created_at: "2026-12-18 10:20:00" }),
      makeCall({ id: 3, source: "seed", created_at: "2026-12-16 09:10:00" }),
      makeCall({ id: 4, source: "seed", created_at: "2026-11-01 09:10:00" }), // outside month
      makeCall({ id: 5, source: "live", created_at: "" }), // invalid timestamp skipped
    ];

    const weekData = buildHeatmapData({
      calls,
      updates: [],
      timeline: [],
      employees: [],
      anchorDate,
      metric: "calls",
      range: "week",
    });

    assert.equal(weekData.cells.length, 7);
    assert.equal(weekData.cells[0].length, 24);
    assert.equal(weekData.totalCount, 3);
    assert.deepEqual(weekData.sources, { live: 1, simulated: 1, seed: 1 });

    // Fri 10:00 cell (dayIndex 4, hour 10)
    const fri10 = weekData.cells[4][10];
    assert.equal(fri10.count, 2);
    assert.deepEqual(fri10.sources, { live: 1, simulated: 1, seed: 0 });
    assert.ok(fri10.level >= 1);

    // Empty cell has zero count and level 0
    const sun00 = weekData.cells[6][0];
    assert.equal(sun00.count, 0);
    assert.equal(sun00.level, 0);
    assert.match(formatCellSummary(sun00, "calls"), /Sun 00:00 IST · 0 calls/);

    // Today range only includes anchorDate
    const todayData = buildHeatmapData({
      calls,
      updates: [],
      timeline: [],
      employees: [],
      anchorDate,
      metric: "calls",
      range: "today",
    });
    assert.equal(todayData.totalCount, 2);
    assert.deepEqual(todayData.sources, { live: 1, simulated: 1, seed: 0 });
  });

  it("counts blockers strictly from UpdateRow.blockers and tracks source breakdown", () => {
    const updates: UpdateRow[] = [
      makeUpdate({
        id: 1,
        call_source: "simulated",
        blockers: ["Waiting on API schema", "Staging Redis pool"],
        created_at: "2026-12-18 11:00:00",
      }),
      makeUpdate({
        id: 2,
        call_source: "seed",
        blockers: [],
        created_at: "2026-12-18 11:15:00",
      }),
    ];

    const data = buildHeatmapData({
      calls: [],
      updates,
      timeline: [],
      employees: [],
      anchorDate,
      metric: "blockers",
      range: "week",
    });

    assert.equal(data.totalCount, 2);
    assert.equal(data.cells[4][11].count, 2);
    assert.deepEqual(data.sources, { live: 0, simulated: 2, seed: 0 });
  });

  it("deduplicates check-ins between UpdateRow and TimelineEvent by update_id", () => {
    const updates: UpdateRow[] = [makeUpdate({ id: 42, created_at: "2026-12-18 10:00:00", call_source: "live" })];
    const timeline: TimelineEvent[] = [
      { type: "update", at: "2026-12-18 10:00:00", employee: "Rahul Mehta", update_id: 42, source: "live", text: "Update" },
      { type: "promise", at: "2026-12-18 10:30:00", employee: "Rahul Mehta", update_id: null, source: "simulated", text: "Promise" },
    ];

    const data = buildHeatmapData({
      calls: [],
      updates,
      timeline,
      employees: [],
      anchorDate,
      metric: "checkins",
      range: "today",
    });

    assert.equal(data.totalCount, 2);
    assert.deepEqual(data.sources, { live: 1, simulated: 1, seed: 0 });
  });

  it("enforces consent and skipping_today when computing calling windows", () => {
    const employees: Employee[] = [
      makeEmployee({ id: 1, consent: true, skipping_today: false, calling_window_start: "09:00", calling_window_end: "11:00" }),
      makeEmployee({ id: 2, consent: false, skipping_today: false, calling_window_start: "09:00", calling_window_end: "11:00" }),
      makeEmployee({ id: 3, consent: true, skipping_today: true, calling_window_start: "09:00", calling_window_end: "11:00" }),
    ];

    const todayWindows = buildHeatmapData({
      calls: [],
      updates: [],
      timeline: [],
      employees,
      anchorDate,
      metric: "windows",
      range: "today",
    });

    // Only employee 1 is consented and not skipping today; hours 09 and 10 on Friday (dayIndex 4)
    assert.equal(todayWindows.consentedCount, 1);
    assert.equal(todayWindows.cells[4][9].count, 1);
    assert.equal(todayWindows.cells[4][10].count, 1);
    assert.equal(todayWindows.cells[4][11].count, 0);
    assert.equal(todayWindows.cells[0][9].count, 0);

    const weekWindows = buildHeatmapData({
      calls: [],
      updates: [],
      timeline: [],
      employees,
      anchorDate,
      metric: "windows",
      range: "week",
    });

    // Week includes employees 1 and 3 (both consented), never employee 2 (consent: false), Mon-Fri
    assert.equal(weekWindows.consentedCount, 2);
    assert.equal(weekWindows.cells[0][9].count, 2);
    assert.equal(weekWindows.cells[4][10].count, 2);
    assert.equal(weekWindows.cells[5][9].count, 0); // Saturday
  });
});
