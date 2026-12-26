import assert from "node:assert/strict";
import test from "node:test";
import {
  bucketCallsByDate,
  bucketCommitmentEventsByDate,
  bucketEvidenceByDate,
  bucketUpdatesByDate,
  describeTrend,
  formatCommitmentLevel,
  normalizeDatedPoints,
} from "../lib/series.ts";

test("normalizeDatedPoints filters invalid dates/values, deduplicates, and sorts ascending without gap-filling", () => {
  const result = normalizeDatedPoints([
    { date: "2026-12-18", value: 10 },
    { date: "invalid", value: 99 },
    { date: "2026-12-16", value: 4 },
    { date: "2026-12-16", value: 6 },
    { date: "2026-12-19", value: Number.NaN },
  ]);

  assert.deepEqual(result, [
    { date: "2026-12-16", value: 6 },
    { date: "2026-12-18", value: 10 },
  ]);
});

test("bucketUpdatesByDate groups updates and blockers by ISO date, supports team and upToDate filters", () => {
  const rows = [
    { id: 1, employee_id: 10, employee_name: "A", update_date: "2026-12-18", blockers: ["b1", "b2"], dependencies: [], uncertain_dependencies: [], previous_commitment_status: "unknown", extraction_method: "rules", corrected: false },
    { id: 2, employee_id: 20, employee_name: "B", update_date: "2026-12-18", blockers: [], dependencies: [], uncertain_dependencies: [], previous_commitment_status: "unknown", extraction_method: "rules", corrected: false },
    { id: 3, employee_id: 10, employee_name: "A", update_date: "2026-12-16", blockers: ["b0"], dependencies: [], uncertain_dependencies: [], previous_commitment_status: "unknown", extraction_method: "rules", corrected: false },
    { id: 4, employee_id: 10, employee_name: "A", update_date: "2026-12-19", blockers: ["future"], dependencies: [], uncertain_dependencies: [], previous_commitment_status: "unknown", extraction_method: "rules", corrected: false },
  ];

  const all = bucketUpdatesByDate(rows, { upToDate: "2026-12-18" });
  assert.deepEqual(all.updatesReceived, [
    { date: "2026-12-16", value: 1 },
    { date: "2026-12-18", value: 2 },
  ]);
  assert.deepEqual(all.activeBlockers, [
    { date: "2026-12-16", value: 1 },
    { date: "2026-12-18", value: 2 },
  ]);

  const teamOnly = bucketUpdatesByDate(rows, {
    employeeIds: new Set([10]),
    upToDate: "2026-12-18",
  });
  assert.deepEqual(teamOnly.updatesReceived, [
    { date: "2026-12-16", value: 1 },
    { date: "2026-12-18", value: 1 },
  ]);
});

test("bucketEvidenceByDate counts evidence per date in ascending order", () => {
  const evidence = [
    { update_id: 3, employee: "Rahul", update_date: "2026-12-18", quote: "still blocked" },
    { update_id: 1, employee: "Rahul", update_date: "2026-12-16", quote: "blocked" },
    { update_id: 2, employee: "Rahul", update_date: "2026-12-18", quote: "second quote" },
    { update_id: 4, employee: "Rahul", update_date: null, quote: "undated" },
  ];

  assert.deepEqual(bucketEvidenceByDate(evidence), [
    { date: "2026-12-16", value: 1 },
    { date: "2026-12-18", value: 2 },
  ]);
});

test("bucketCallsByDate computes daily volume and average duration without zero-filling missing durations", () => {
  const calls = [
    { id: 1, employee_id: 1, employee_name: "A", status: "completed", source: "seed", is_simulated: true, call_date: "2026-12-17", duration_seconds: 120, processing_status: "processed", created_at: "2026-12-17T09:00:00Z", has_transcript: true },
    { id: 2, employee_id: 2, employee_name: "B", status: "completed", source: "seed", is_simulated: true, call_date: "2026-12-17", duration_seconds: 180, processing_status: "processed", created_at: "2026-12-17T09:05:00Z", has_transcript: true },
    { id: 3, employee_id: 3, employee_name: "C", status: "failed", source: "seed", is_simulated: true, call_date: "2026-12-16", duration_seconds: null, processing_status: "failed", created_at: "2026-12-16T09:00:00Z", has_transcript: false },
    { id: 4, employee_id: 1, employee_name: "A", status: "completed", source: "seed", is_simulated: true, call_date: "2026-12-18", duration_seconds: 90, processing_status: "processed", created_at: "2026-12-18T09:00:00Z", has_transcript: true },
  ];

  const { volume, avgDuration } = bucketCallsByDate(calls);
  assert.deepEqual(volume, [
    { date: "2026-12-16", value: 1 },
    { date: "2026-12-17", value: 2 },
    { date: "2026-12-18", value: 1 },
  ]);
  assert.deepEqual(avgDuration, [
    { date: "2026-12-17", value: 150 },
    { date: "2026-12-18", value: 90 },
  ]);
});

test("bucketCommitmentEventsByDate uses latest event per day and maps status progression", () => {
  const events = [
    { id: 1, status: "open", day: "2026-12-16", actor: "standly", created_at: "2026-12-16T09:00:00Z" },
    { id: 2, status: "in_progress", day: "2026-12-16", actor: "standly", created_at: "2026-12-16T10:00:00Z" },
    { id: 3, status: "reported_done", day: "2026-12-18", actor: "standly", created_at: "2026-12-18T09:00:00Z" },
  ];

  const series = bucketCommitmentEventsByDate(events);
  assert.deepEqual(series, [
    { date: "2026-12-16", value: 2 },
    { date: "2026-12-18", value: 3 },
  ]);

  const label = describeTrend(series, "Progression", { formatValue: formatCommitmentLevel });
  assert.match(label, /trending up from in progress to reported done across 2 days/);
});
