/**
 * Unit and integration verification for Verdo's offline synthetic ledger
 * (`lib/seed.ts` and `lib/data.ts`).
 *
 * Uses Node's built-in test runner and the repo's existing TypeScript compiler
 * with zero additional dependencies.
 */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { pathToFileURL } from "node:url";

const frontendDir = path.resolve(import.meta.dirname, "..");
const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "verdo-ledger-test-"));

let seedMod;
let dataMod;

before(async () => {
  const tscBin = path.join(frontendDir, "node_modules", ".bin", "tsc");
  execFileSync(
    tscBin,
    [
      path.join(frontendDir, "lib", "seed.ts"),
      path.join(frontendDir, "lib", "data.ts"),
      "--outDir",
      tempDir,
      "--module",
      "commonjs",
      "--target",
      "ES2022",
      "--moduleResolution",
      "node",
      "--esModuleInterop",
      "--skipLibCheck",
      "--strict",
    ],
    { cwd: frontendDir, stdio: "pipe" },
  );

  seedMod = await import(pathToFileURL(path.join(tempDir, "seed.js")).href);
  dataMod = await import(pathToFileURL(path.join(tempDir, "data.js")).href);
});

after(() => {
  fs.rmSync(tempDir, { recursive: true, force: true });
});

describe("Verdo synthetic ledger seed integrity", () => {
  it("produces deterministic snapshots and passes referential integrity", () => {
    const first = seedMod.createSeedLedger();
    const second = seedMod.createSeedLedger();
    assert.deepEqual(first, second, "Seed ledger must be 100% deterministic across calls");

    const report = seedMod.validateSeedIntegrity(first);
    assert.equal(report.valid, true, `Integrity errors: ${report.errors.join("; ")}`);
    assert.ok(report.evidenceCount >= 10, "Expected comprehensive baseline source evidence");
    assert.ok(report.checkedReferences > 25, "Expected thorough foreign-key & evidence checks");
  });

  it("rejects broken evidence or foreign key references in validateSeedIntegrity", () => {
    const broken = seedMod.createSeedLedger();
    broken.b2bOrders[0].batchId = "bat-does-not-exist";
    broken.emissionsInventories[0].evidenceIds = ["ev-missing"];

    const report = seedMod.validateSeedIntegrity(broken);
    assert.equal(report.valid, false);
    assert.ok(report.errors.some((e) => e.includes("bat-does-not-exist")));
    assert.ok(report.errors.some((e) => e.includes("ev-missing")));
  });

  it("links every overview KPI figure to existing source evidence records", async () => {
    dataMod.resetLedger();
    const overview = await dataMod.getLedgerOverview();
    const evidenceRes = await dataMod.listSourceEvidence();
    const evidenceIds = new Set(evidenceRes.items.map((e) => e.id));

    for (const [metricName, figure] of Object.entries(overview.metrics)) {
      assert.equal(typeof figure.value, "number", `${metricName} must be numeric`);
      assert.ok(figure.evidenceIds.length >= 1, `${metricName} must cite at least one evidence ID`);
      for (const evId of figure.evidenceIds) {
        assert.ok(
          evidenceIds.has(evId),
          `${metricName} cites unknown source evidence "${evId}"`,
        );
      }
    }
  });
});

describe("Verdo data facade queries, filtering, and copy isolation", () => {
  it("supports URL searchParams filtering, search, sorting, and safe empty results", async () => {
    dataMod.resetLedger();

    const scope1 = await dataMod.listEmissionsInventories({ scope: "scope_1" });
    assert.equal(scope1.total, 1);
    assert.equal(scope1.items[0].id, "inv-2026-q1-s1");

    const searchRes = await dataMod.listCreditBatches({ q: "biochar", sort: "unitPriceUsd", dir: "asc" });
    assert.equal(searchRes.total, 1);
    assert.equal(searchRes.items[0].id, "bat-biochar-01");

    const unmatched = await dataMod.listB2BOrders({ q: "nonexistent-counterparty-xyz" });
    assert.equal(unmatched.isEmpty, true);
    assert.equal(unmatched.total, 0);
    assert.deepEqual(unmatched.items, []);

    const missingOrder = await dataMod.getB2BOrderById("ord-missing-999");
    assert.equal(missingOrder, null);
  });

  it("returns deep copies so callers cannot mutate process-local ledger state", async () => {
    dataMod.resetLedger();

    const batches = await dataMod.listCreditBatches();
    const originalTonnes = batches.items[0].availableTonnes;
    batches.items[0].availableTonnes = 999999;
    batches.items[0].evidenceIds.push("ev-tampered");

    const freshBatches = await dataMod.listCreditBatches();
    assert.equal(freshBatches.items[0].availableTonnes, originalTonnes);
    assert.ok(!freshBatches.items[0].evidenceIds.includes("ev-tampered"));
  });

  it("provides deterministic local desk persona helper without backend auth", () => {
    const defaultPersona = dataMod.getLocalDeskPersona();
    assert.equal(defaultPersona.role, "desk_lead");

    const opsPersona = dataMod.getLocalDeskPersona("persona-ops-analyst");
    assert.equal(opsPersona.role, "operations_analyst");

    const fallbackPersona = dataMod.getLocalDeskPersona("unknown-persona-id");
    assert.equal(fallbackPersona.id, defaultPersona.id);
  });
});

describe("Verdo mutations and strictly append-only audit log", () => {
  it("validates approval transitions, updates linked entities, and appends immutable audit entries", async () => {
    dataMod.resetLedger();
    const auditBefore = await dataMod.listAuditLog();
    const countBefore = auditBefore.total;

    // Approve pending retirement apr-2026-02 (450 tCO2e from bat-mangrove-02)
    const batchBefore = await dataMod.getCreditBatchById("bat-mangrove-02");
    const result = await dataMod.decideApproval({
      approvalId: "apr-2026-02",
      decision: "approved",
      actorId: "persona-ops-analyst",
      note: "Verified beneficiary claim documentation.",
    });

    assert.equal(result.ok, true);
    assert.equal(result.approval.status, "approved");
    assert.equal(result.auditEntry.sequence, countBefore + 1);
    assert.equal(result.auditEntry.actorName, "Marcus Chen");
    assert.equal(result.auditEntry.previousState, "pending");
    assert.equal(result.auditEntry.nextState, "approved");

    const batchAfter = await dataMod.getCreditBatchById("bat-mangrove-02");
    assert.equal(batchAfter.availableTonnes, batchBefore.availableTonnes - 450);
    assert.equal(batchAfter.retiredTonnes, batchBefore.retiredTonnes + 450);

    const retirementAfter = await dataMod.getRetirementById("ret-2026-202");
    assert.equal(retirementAfter.status, "retired");
    assert.ok(retirementAfter.retiredAt);

    // Double-approval must be rejected without appending another audit entry
    const duplicate = await dataMod.decideApproval({
      approvalId: "apr-2026-02",
      decision: "approved",
    });
    assert.equal(duplicate.ok, false);
    assert.equal(duplicate.code, "INVALID_TRANSITION");

    const auditAfter = await dataMod.listAuditLog();
    assert.equal(auditAfter.total, countBefore + 1);

    // Current ledger must remain referentially intact after mutation
    const integrity = dataMod.verifyCurrentLedgerIntegrity();
    assert.equal(integrity.valid, true, `Post-mutation integrity errors: ${integrity.errors.join("; ")}`);
  });

  it("exposes no edit or delete APIs for audit log entries", () => {
    const exportedNames = Object.keys(dataMod);
    const forbidden = exportedNames.filter((name) =>
      /(update|edit|delete|remove|clear|truncate).*audit/i.test(name),
    );
    assert.deepEqual(forbidden, [], `Audit log must be strictly append-only; found: ${forbidden.join(", ")}`);
  });

  it("restores deterministic baseline state on resetLedger()", async () => {
    dataMod.resetLedger();
    await dataMod.decideOrder({
      orderId: "ord-2026-102",
      decision: "approved",
      actorId: "persona-desk-lead",
    });
    const mutated = await dataMod.getB2BOrderById("ord-2026-102");
    assert.equal(mutated.status, "approved");

    dataMod.resetLedger();
    const restored = await dataMod.getB2BOrderById("ord-2026-102");
    assert.equal(restored.status, "pending_approval");
  });
});

describe("Verdo deterministic simulation flags", () => {
  it("supports simulate=empty, simulate=error, and simulate=delay", async () => {
    dataMod.resetLedger();

    const emptyRes = await dataMod.listApprovals({ simulate: "empty" });
    assert.equal(emptyRes.isEmpty, true);
    assert.equal(emptyRes.total, 0);
    assert.equal(emptyRes.simulated, "empty");

    const emptyOverview = await dataMod.getLedgerOverview({ simulate: "empty" });
    assert.equal(emptyOverview.isEmpty, true);
    assert.equal(emptyOverview.metrics.totalEmissionsTonnes.value, 0);

    await assert.rejects(
      () => dataMod.listEmissionsInventories({ simulate: "error" }),
      (err) => err instanceof dataMod.VerdoDataError && err.code === "SIMULATED_ERROR",
    );

    const delayed = await dataMod.listPartnerAccounts({ simulate: "delay" });
    assert.equal(delayed.simulated, "delay");
    assert.ok(delayed.total > 0);
  });
});
