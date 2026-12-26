/**
 * Server-owned Next.js data facade for Verdo offline workflows.
 *
 * Centralizes all synthetic ledger reads and Server Action mutations in
 * process-local server memory with:
 * - Deep-cloned query outputs so callers cannot mutate ledger state directly.
 * - Deterministic URL searchParams filtering, search, and stable sorting.
 * - Deterministic simulation flags (`empty`, `error`, `delay`) for testing UI states.
 * - Strictly append-only, frozen audit log entries (no edit/delete APIs).
 */

import {
  DEFAULT_PERSONA_ID,
  SEED_AS_OF,
  createSeedLedger,
  validateSeedIntegrity,
  type ApprovalRequest,
  type ApprovalStatus,
  type ApprovalTargetType,
  type AuditAction,
  type AuditEntityType,
  type AuditLogEntry,
  type B2BOrder,
  type B2BOrderStatus,
  type CreditBatch,
  type CreditBatchStatus,
  type CreditRegistry,
  type EmissionsInventory,
  type EmissionsScope,
  type EvidenceKind,
  type InventoryStatus,
  type LocalDeskPersona,
  type MrvRound,
  type MrvRoundStatus,
  type PartnerAccount,
  type PartnerAccountType,
  type PartnerKycStatus,
  type RetirementRecord,
  type RetirementStatus,
  type SeedIntegrityReport,
  type SourceEvidence,
  type TrackedFigure,
  type VerdoLedgerState,
} from "./seed";

export type VerdoSearchParams = Record<string, string | string[] | undefined>;
export type VerdoSimulationMode = "none" | "empty" | "error" | "delay";
export type SortDirection = "asc" | "desc";

export type VerdoErrorCode =
  | "SIMULATED_ERROR"
  | "NOT_FOUND"
  | "INVALID_TRANSITION"
  | "INSUFFICIENT_TONNES"
  | "VALIDATION_ERROR";

export class VerdoDataError extends Error {
  readonly code: VerdoErrorCode;

  constructor(code: VerdoErrorCode, message: string) {
    super(message);
    this.name = "VerdoDataError";
    this.code = code;
  }
}

export interface ListQueryResult<T> {
  items: T[];
  total: number;
  isEmpty: boolean;
  simulated: VerdoSimulationMode;
  appliedFilters: Record<string, string>;
}

export interface LedgerOverview {
  seedVersion: string;
  asOf: string;
  simulated: VerdoSimulationMode;
  isEmpty: boolean;
  metrics: {
    totalEmissionsTonnes: TrackedFigure;
    availableCreditTonnes: TrackedFigure;
    retiredCreditTonnes: TrackedFigure;
    pendingApprovalsCount: TrackedFigure;
    openOrderValueUsd: TrackedFigure;
    verifiedMrvTonnes: TrackedFigure;
    auditEntryCount: TrackedFigure;
  };
}

export interface MutationFailure {
  ok: false;
  code: VerdoErrorCode;
  message: string;
}

export interface ApprovalMutationSuccess {
  ok: true;
  approval: ApprovalRequest;
  auditEntry: AuditLogEntry;
}

export type ApprovalMutationResult = ApprovalMutationSuccess | MutationFailure;

export interface OrderMutationSuccess {
  ok: true;
  order: B2BOrder;
  auditEntry: AuditLogEntry;
}

export type OrderMutationResult = OrderMutationSuccess | MutationFailure;

export interface RetirementMutationSuccess {
  ok: true;
  retirement: RetirementRecord;
  batch: CreditBatch;
  auditEntry: AuditLogEntry;
}

export type RetirementMutationResult = RetirementMutationSuccess | MutationFailure;

export interface MrvMutationSuccess {
  ok: true;
  mrvRound: MrvRound;
  auditEntry: AuditLogEntry;
}

export type MrvMutationResult = MrvMutationSuccess | MutationFailure;

export interface QueryOptions {
  q?: string;
  sort?: string;
  dir?: SortDirection;
  simulate?: VerdoSimulationMode;
}

declare global {
  var __verdoLedgerStore: VerdoLedgerState | undefined;
}

function deepClone<T>(value: T): T {
  return structuredClone(value);
}

function getStore(): VerdoLedgerState {
  if (!globalThis.__verdoLedgerStore) {
    globalThis.__verdoLedgerStore = createSeedLedger();
  }
  return globalThis.__verdoLedgerStore;
}

/**
 * Restores the process-local Verdo ledger to its deterministic baseline seed.
 * Intended for automated tests and offline demo resets.
 */
export function resetLedger(): VerdoLedgerState {
  globalThis.__verdoLedgerStore = createSeedLedger();
  return deepClone(globalThis.__verdoLedgerStore);
}

/**
 * Validates the current in-memory ledger state against all referential integrity rules.
 */
export function verifyCurrentLedgerIntegrity(): SeedIntegrityReport {
  return validateSeedIntegrity(getStore());
}

export function readSearchParam(
  params: VerdoSearchParams | undefined,
  key: string,
): string | undefined {
  if (!params) return undefined;
  const raw = params[key];
  if (Array.isArray(raw)) {
    const first = raw[0]?.trim();
    return first ? first : undefined;
  }
  const trimmed = raw?.trim();
  return trimmed ? trimmed : undefined;
}

export function parseSimulationMode(
  input?: VerdoSearchParams | { simulate?: string } | VerdoSimulationMode,
): VerdoSimulationMode {
  if (!input) return "none";
  const raw =
    typeof input === "string"
      ? input
      : "simulate" in input
        ? Array.isArray(input.simulate)
          ? input.simulate[0]
          : input.simulate
        : undefined;
  const normalized = raw?.trim().toLowerCase();
  if (normalized === "empty" || normalized === "error" || normalized === "delay") {
    return normalized;
  }
  return "none";
}

function parseDirection(raw?: string): SortDirection {
  return raw?.trim().toLowerCase() === "desc" ? "desc" : "asc";
}

async function applySimulation(mode: VerdoSimulationMode, contextLabel: string): Promise<void> {
  if (mode === "error") {
    throw new VerdoDataError(
      "SIMULATED_ERROR",
      `Simulated offline data error while loading ${contextLabel}.`,
    );
  }
  if (mode === "delay") {
    await new Promise((resolve) => setTimeout(resolve, 150));
  }
}

function matchesSearch(haystack: Array<string | number | null | undefined>, query?: string): boolean {
  if (!query) return true;
  const needle = query.trim().toLowerCase();
  if (!needle) return true;
  return haystack.some((field) => String(field ?? "").toLowerCase().includes(needle));
}

function compareValues(a: string | number | null, b: string | number | null): number {
  if (a === b) return 0;
  if (a === null) return 1;
  if (b === null) return -1;
  if (typeof a === "number" && typeof b === "number") {
    return a - b;
  }
  return String(a).localeCompare(String(b), "en", { sensitivity: "base" });
}

function sortDeterministically<T extends { id: string }>(
  items: T[],
  extractor: (item: T) => string | number | null,
  dir: SortDirection,
): T[] {
  const factor = dir === "desc" ? -1 : 1;
  return [...items].sort((left, right) => {
    const primary = compareValues(extractor(left), extractor(right));
    if (primary !== 0) return primary * factor;
    return left.id.localeCompare(right.id, "en");
  });
}

function collectUniqueEvidenceIds(items: readonly { evidenceIds: readonly string[] }[]): string[] {
  const seen = new Set<string>();
  const ordered: string[] = [];
  for (const item of items) {
    for (const id of item.evidenceIds) {
      if (!seen.has(id)) {
        seen.add(id);
        ordered.push(id);
      }
    }
  }
  if (ordered.length === 0) {
    ordered.push("ev-ledger-genesis");
  }
  return ordered;
}

function nextDeterministicTimestamp(sequence: number): string {
  const baseMs = Date.parse(SEED_AS_OF);
  const offsetMs = sequence * 60_000;
  return new Date(baseMs + offsetMs).toISOString().replace(".000Z", "Z");
}

function appendAuditEntry(
  store: VerdoLedgerState,
  input: {
    actor: LocalDeskPersona;
    action: AuditAction;
    entityType: AuditEntityType;
    entityId: string;
    previousState: string | null;
    nextState: string;
    note: string;
    evidenceIds: readonly string[];
  },
): AuditLogEntry {
  const nextSequence = store.auditLog.length + 1;
  const id = `aud-${String(nextSequence).padStart(4, "0")}`;
  const timestamp = nextDeterministicTimestamp(nextSequence);
  const resolvedEvidence =
    input.evidenceIds.length > 0 ? [...input.evidenceIds] : ["ev-ledger-genesis"];

  const entry: AuditLogEntry = Object.freeze({
    id,
    sequence: nextSequence,
    timestamp,
    actorId: input.actor.id,
    actorName: input.actor.name,
    actorRole: input.actor.roleLabel,
    action: input.action,
    entityType: input.entityType,
    entityId: input.entityId,
    previousState: input.previousState,
    nextState: input.nextState,
    note: input.note,
    evidenceIds: Object.freeze(resolvedEvidence),
  });

  store.auditLog.push(entry);
  return entry;
}

/**
 * Returns the active local desk persona without contacting any backend auth API.
 * Falls back deterministically to the Carbon Desk Lead when personaId is omitted or unknown.
 */
export function getLocalDeskPersona(personaId?: string): LocalDeskPersona {
  const store = getStore();
  const normalized = personaId?.trim();
  const found = normalized
    ? store.personas.find((p) => p.id === normalized || p.role === normalized)
    : undefined;
  const selected =
    found ??
    store.personas.find((p) => p.id === DEFAULT_PERSONA_ID) ??
    store.personas[0];
  return deepClone(selected);
}

export function listLocalDeskPersonas(): LocalDeskPersona[] {
  return deepClone(getStore().personas);
}

/**
 * Returns aggregated KPI figures where every metric links to valid source evidence IDs.
 */
export async function getLedgerOverview(
  params?: VerdoSearchParams | { simulate?: VerdoSimulationMode },
): Promise<LedgerOverview> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "ledger overview");

  const store = getStore();
  if (simulate === "empty") {
    const emptyFigure = (unit: string): TrackedFigure => ({
      value: 0,
      unit,
      evidenceIds: ["ev-ledger-genesis"],
    });
    return {
      seedVersion: store.seedVersion,
      asOf: store.asOf,
      simulated: "empty",
      isEmpty: true,
      metrics: {
        totalEmissionsTonnes: emptyFigure("tCO2e"),
        availableCreditTonnes: emptyFigure("tCO2e"),
        retiredCreditTonnes: emptyFigure("tCO2e"),
        pendingApprovalsCount: emptyFigure("approvals"),
        openOrderValueUsd: emptyFigure("USD"),
        verifiedMrvTonnes: emptyFigure("tCO2e"),
        auditEntryCount: emptyFigure("entries"),
      },
    };
  }

  const totalEmissions = store.emissionsInventories.reduce((acc, i) => acc + i.tonnesCo2e, 0);
  const availableCredits = store.creditBatches.reduce((acc, b) => acc + b.availableTonnes, 0);
  const retiredCredits = store.creditBatches.reduce((acc, b) => acc + b.retiredTonnes, 0);
  const pendingApprovals = store.approvals.filter((a) => a.status === "pending");
  const openOrders = store.b2bOrders.filter(
    (o) => o.status === "pending_approval" || o.status === "approved",
  );
  const openOrderValueUsd = openOrders.reduce((acc, o) => acc + o.totalUsd, 0);
  const verifiedMrv = store.mrvRounds.filter((m) => m.status === "verified");
  const verifiedMrvTonnes = verifiedMrv.reduce((acc, m) => acc + m.measuredTonnes, 0);

  return {
    seedVersion: store.seedVersion,
    asOf: store.asOf,
    simulated: simulate,
    isEmpty: false,
    metrics: {
      totalEmissionsTonnes: {
        value: totalEmissions,
        unit: "tCO2e",
        evidenceIds: collectUniqueEvidenceIds(store.emissionsInventories),
      },
      availableCreditTonnes: {
        value: availableCredits,
        unit: "tCO2e",
        evidenceIds: collectUniqueEvidenceIds(store.creditBatches),
      },
      retiredCreditTonnes: {
        value: retiredCredits,
        unit: "tCO2e",
        evidenceIds: collectUniqueEvidenceIds(
          store.retirements.length > 0 ? store.retirements : store.creditBatches,
        ),
      },
      pendingApprovalsCount: {
        value: pendingApprovals.length,
        unit: "approvals",
        evidenceIds: collectUniqueEvidenceIds(
          pendingApprovals.length > 0 ? pendingApprovals : store.approvals,
        ),
      },
      openOrderValueUsd: {
        value: openOrderValueUsd,
        unit: "USD",
        evidenceIds: collectUniqueEvidenceIds(
          openOrders.length > 0 ? openOrders : store.b2bOrders,
        ),
      },
      verifiedMrvTonnes: {
        value: verifiedMrvTonnes,
        unit: "tCO2e",
        evidenceIds: collectUniqueEvidenceIds(
          verifiedMrv.length > 0 ? verifiedMrv : store.mrvRounds,
        ),
      },
      auditEntryCount: {
        value: store.auditLog.length,
        unit: "entries",
        evidenceIds: collectUniqueEvidenceIds(store.auditLog),
      },
    },
  };
}

export async function listEmissionsInventories(
  params?: VerdoSearchParams & { scope?: EmissionsScope; status?: InventoryStatus; period?: string },
): Promise<ListQueryResult<EmissionsInventory>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "emissions inventories");

  const q = readSearchParam(params, "q");
  const scope = readSearchParam(params, "scope");
  const status = readSearchParam(params, "status");
  const period = readSearchParam(params, "period");
  const sort = readSearchParam(params, "sort") ?? "tonnesCo2e";
  const dir = parseDirection(readSearchParam(params, "dir") ?? "desc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (scope) appliedFilters.scope = scope;
  if (status) appliedFilters.status = status;
  if (period) appliedFilters.period = period;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().emissionsInventories.filter((inv) => {
    if (scope && inv.scope !== scope) return false;
    if (status && inv.status !== status) return false;
    if (period && inv.reportingPeriod !== period) return false;
    return matchesSearch(
      [inv.id, inv.facility, inv.category, inv.region, inv.reportingPeriod, inv.methodology],
      q,
    );
  });

  const sorted = sortDeterministically(
    filtered,
    (inv) => {
      if (sort === "facility") return inv.facility;
      if (sort === "period") return inv.reportingPeriod;
      if (sort === "scope") return inv.scope;
      return inv.tonnesCo2e;
    },
    dir,
  );

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

export async function getEmissionsInventoryById(
  id: string,
  params?: VerdoSearchParams,
): Promise<EmissionsInventory | null> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, `emissions inventory ${id}`);
  if (simulate === "empty") return null;
  const found = getStore().emissionsInventories.find((inv) => inv.id === id);
  return found ? deepClone(found) : null;
}

export async function listCreditBatches(
  params?: VerdoSearchParams & { registry?: CreditRegistry; status?: CreditBatchStatus },
): Promise<ListQueryResult<CreditBatch>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "credit batches");

  const q = readSearchParam(params, "q");
  const registry = readSearchParam(params, "registry");
  const status = readSearchParam(params, "status");
  const sort = readSearchParam(params, "sort") ?? "availableTonnes";
  const dir = parseDirection(readSearchParam(params, "dir") ?? "desc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (registry) appliedFilters.registry = registry;
  if (status) appliedFilters.status = status;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().creditBatches.filter((batch) => {
    if (registry && batch.registry !== registry) return false;
    if (status && batch.status !== status) return false;
    return matchesSearch(
      [batch.id, batch.projectName, batch.registry, batch.methodology, batch.region, batch.vintageYear],
      q,
    );
  });

  const sorted = sortDeterministically(
    filtered,
    (batch) => {
      if (sort === "projectName") return batch.projectName;
      if (sort === "unitPriceUsd") return batch.unitPriceUsd;
      if (sort === "vintageYear") return batch.vintageYear;
      return batch.availableTonnes;
    },
    dir,
  );

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

export async function getCreditBatchById(
  id: string,
  params?: VerdoSearchParams,
): Promise<CreditBatch | null> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, `credit batch ${id}`);
  if (simulate === "empty") return null;
  const found = getStore().creditBatches.find((b) => b.id === id);
  return found ? deepClone(found) : null;
}

export async function listB2BOrders(
  params?: VerdoSearchParams & { status?: B2BOrderStatus; partnerId?: string },
): Promise<ListQueryResult<B2BOrder>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "B2B orders");

  const q = readSearchParam(params, "q");
  const status = readSearchParam(params, "status");
  const partnerId = readSearchParam(params, "partnerId");
  const sort = readSearchParam(params, "sort") ?? "createdAt";
  const dir = parseDirection(readSearchParam(params, "dir") ?? "desc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (status) appliedFilters.status = status;
  if (partnerId) appliedFilters.partnerId = partnerId;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().b2bOrders.filter((order) => {
    if (status && order.status !== status) return false;
    if (partnerId && order.partnerId !== partnerId) return false;
    return matchesSearch(
      [order.id, order.orderNumber, order.partnerId, order.batchId, order.requestedBy, order.status],
      q,
    );
  });

  const sorted = sortDeterministically(
    filtered,
    (order) => {
      if (sort === "totalUsd") return order.totalUsd;
      if (sort === "tonnes") return order.tonnes;
      if (sort === "orderNumber") return order.orderNumber;
      return order.createdAt;
    },
    dir,
  );

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

export async function getB2BOrderById(
  id: string,
  params?: VerdoSearchParams,
): Promise<B2BOrder | null> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, `B2B order ${id}`);
  if (simulate === "empty") return null;
  const found = getStore().b2bOrders.find((o) => o.id === id);
  return found ? deepClone(found) : null;
}

export async function listRetirements(
  params?: VerdoSearchParams & { status?: RetirementStatus; partnerId?: string },
): Promise<ListQueryResult<RetirementRecord>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "retirements");

  const q = readSearchParam(params, "q");
  const status = readSearchParam(params, "status");
  const partnerId = readSearchParam(params, "partnerId");
  const sort = readSearchParam(params, "sort") ?? "requestedAt";
  const dir = parseDirection(readSearchParam(params, "dir") ?? "desc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (status) appliedFilters.status = status;
  if (partnerId) appliedFilters.partnerId = partnerId;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().retirements.filter((ret) => {
    if (status && ret.status !== status) return false;
    if (partnerId && ret.partnerId !== partnerId) return false;
    return matchesSearch(
      [ret.id, ret.certificateCode, ret.beneficiaryName, ret.batchId, ret.partnerId, ret.claimPeriod],
      q,
    );
  });

  const sorted = sortDeterministically(
    filtered,
    (ret) => {
      if (sort === "tonnes") return ret.tonnes;
      if (sort === "certificateCode") return ret.certificateCode;
      return ret.requestedAt;
    },
    dir,
  );

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

export async function getRetirementById(
  id: string,
  params?: VerdoSearchParams,
): Promise<RetirementRecord | null> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, `retirement ${id}`);
  if (simulate === "empty") return null;
  const found = getStore().retirements.find((r) => r.id === id);
  return found ? deepClone(found) : null;
}

export async function listMrvRounds(
  params?: VerdoSearchParams & { status?: MrvRoundStatus; batchId?: string },
): Promise<ListQueryResult<MrvRound>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "MRV rounds");

  const q = readSearchParam(params, "q");
  const status = readSearchParam(params, "status");
  const batchId = readSearchParam(params, "batchId");
  const sort = readSearchParam(params, "sort") ?? "submittedAt";
  const dir = parseDirection(readSearchParam(params, "dir") ?? "desc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (status) appliedFilters.status = status;
  if (batchId) appliedFilters.batchId = batchId;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().mrvRounds.filter((round) => {
    if (status && round.status !== status) return false;
    if (batchId && round.batchId !== batchId) return false;
    return matchesSearch(
      [round.id, round.batchId, round.verifierOrg, round.monitoringPeriod, round.status],
      q,
    );
  });

  const sorted = sortDeterministically(
    filtered,
    (round) => {
      if (sort === "measuredTonnes") return round.measuredTonnes;
      if (sort === "uncertaintyPct") return round.uncertaintyPct;
      return round.submittedAt;
    },
    dir,
  );

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

export async function getMrvRoundById(
  id: string,
  params?: VerdoSearchParams,
): Promise<MrvRound | null> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, `MRV round ${id}`);
  if (simulate === "empty") return null;
  const found = getStore().mrvRounds.find((m) => m.id === id);
  return found ? deepClone(found) : null;
}

export async function listPartnerAccounts(
  params?: VerdoSearchParams & { accountType?: PartnerAccountType; kycStatus?: PartnerKycStatus },
): Promise<ListQueryResult<PartnerAccount>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "partner accounts");

  const q = readSearchParam(params, "q");
  const accountType = readSearchParam(params, "accountType");
  const kycStatus = readSearchParam(params, "kycStatus");
  const sort = readSearchParam(params, "sort") ?? "name";
  const dir = parseDirection(readSearchParam(params, "dir") ?? "asc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (accountType) appliedFilters.accountType = accountType;
  if (kycStatus) appliedFilters.kycStatus = kycStatus;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().partnerAccounts.filter((partner) => {
    if (accountType && partner.accountType !== accountType) return false;
    if (kycStatus && partner.kycStatus !== kycStatus) return false;
    return matchesSearch(
      [partner.id, partner.name, partner.region, partner.accountType, partner.contactEmail],
      q,
    );
  });

  const sorted = sortDeterministically(
    filtered,
    (partner) => {
      if (sort === "creditLimitUsd") return partner.creditLimitUsd;
      if (sort === "region") return partner.region;
      return partner.name;
    },
    dir,
  );

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

export async function getPartnerAccountById(
  id: string,
  params?: VerdoSearchParams,
): Promise<PartnerAccount | null> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, `partner account ${id}`);
  if (simulate === "empty") return null;
  const found = getStore().partnerAccounts.find((p) => p.id === id);
  return found ? deepClone(found) : null;
}

export async function listApprovals(
  params?: VerdoSearchParams & { status?: ApprovalStatus; targetType?: ApprovalTargetType },
): Promise<ListQueryResult<ApprovalRequest>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "approvals");

  const q = readSearchParam(params, "q");
  const status = readSearchParam(params, "status");
  const targetType = readSearchParam(params, "targetType");
  const sort = readSearchParam(params, "sort") ?? "requestedAt";
  const dir = parseDirection(readSearchParam(params, "dir") ?? "desc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (status) appliedFilters.status = status;
  if (targetType) appliedFilters.targetType = targetType;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().approvals.filter((approval) => {
    if (status && approval.status !== status) return false;
    if (targetType && approval.targetType !== targetType) return false;
    return matchesSearch(
      [approval.id, approval.title, approval.summary, approval.targetId, approval.targetType, approval.requestedBy],
      q,
    );
  });

  const sorted = sortDeterministically(
    filtered,
    (approval) => {
      if (sort === "impactTonnes") return approval.impactTonnes;
      if (sort === "status") return approval.status;
      return approval.requestedAt;
    },
    dir,
  );

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

export async function getApprovalById(
  id: string,
  params?: VerdoSearchParams,
): Promise<ApprovalRequest | null> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, `approval ${id}`);
  if (simulate === "empty") return null;
  const found = getStore().approvals.find((a) => a.id === id);
  return found ? deepClone(found) : null;
}

export async function listSourceEvidence(
  params?: VerdoSearchParams & { kind?: EvidenceKind },
): Promise<ListQueryResult<SourceEvidence>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "source evidence");

  const q = readSearchParam(params, "q");
  const kind = readSearchParam(params, "kind");
  const sort = readSearchParam(params, "sort") ?? "capturedAt";
  const dir = parseDirection(readSearchParam(params, "dir") ?? "desc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (kind) appliedFilters.kind = kind;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().sourceEvidence.filter((ev) => {
    if (kind && ev.kind !== kind) return false;
    return matchesSearch(
      [ev.id, ev.title, ev.sourceSystem, ev.referenceCode, ev.verifiedBy, ev.summary],
      q,
    );
  });

  const sorted = sortDeterministically(
    filtered,
    (ev) => {
      if (sort === "title") return ev.title;
      if (sort === "referenceCode") return ev.referenceCode;
      return ev.capturedAt;
    },
    dir,
  );

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

export async function getSourceEvidenceById(
  id: string,
  params?: VerdoSearchParams,
): Promise<SourceEvidence | null> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, `source evidence ${id}`);
  if (simulate === "empty") return null;
  const found = getStore().sourceEvidence.find((ev) => ev.id === id);
  return found ? deepClone(found) : null;
}

export async function getEvidenceByIds(ids: readonly string[]): Promise<SourceEvidence[]> {
  const wanted = new Set(ids);
  const found = getStore().sourceEvidence.filter((ev) => wanted.has(ev.id));
  return deepClone(found);
}

/**
 * Read-only query over the strictly append-only immutable audit log.
 * No edit or delete mutation APIs exist by design.
 */
export async function listAuditLog(
  params?: VerdoSearchParams & { entityType?: AuditEntityType; entityId?: string },
): Promise<ListQueryResult<AuditLogEntry>> {
  const simulate = parseSimulationMode(params);
  await applySimulation(simulate, "audit log");

  const q = readSearchParam(params, "q");
  const entityType = readSearchParam(params, "entityType");
  const entityId = readSearchParam(params, "entityId");
  const dir = parseDirection(readSearchParam(params, "dir") ?? "desc");

  const appliedFilters: Record<string, string> = {};
  if (q) appliedFilters.q = q;
  if (entityType) appliedFilters.entityType = entityType;
  if (entityId) appliedFilters.entityId = entityId;

  if (simulate === "empty") {
    return { items: [], total: 0, isEmpty: true, simulated: "empty", appliedFilters };
  }

  const filtered = getStore().auditLog.filter((entry) => {
    if (entityType && entry.entityType !== entityType) return false;
    if (entityId && entry.entityId !== entityId) return false;
    return matchesSearch(
      [entry.id, entry.actorName, entry.actorRole, entry.action, entry.entityType, entry.entityId, entry.note],
      q,
    );
  });

  const sorted = sortDeterministically(filtered, (entry) => entry.sequence, dir);

  return {
    items: deepClone(sorted),
    total: sorted.length,
    isEmpty: sorted.length === 0,
    simulated: simulate,
    appliedFilters,
  };
}

/**
 * Validates and applies an approval decision in process-local server memory,
 * synchronizes the linked order / retirement / MRV round (and credit batch balances),
 * and appends a frozen immutable audit log entry.
 */
export async function decideApproval(input: {
  approvalId: string;
  decision: "approved" | "rejected";
  note?: string;
  actorId?: string;
}): Promise<ApprovalMutationResult> {
  const store = getStore();
  const approval = store.approvals.find((a) => a.id === input.approvalId);
  if (!approval) {
    return {
      ok: false,
      code: "NOT_FOUND",
      message: `Approval "${input.approvalId}" was not found.`,
    };
  }
  if (approval.status !== "pending") {
    return {
      ok: false,
      code: "INVALID_TRANSITION",
      message: `Approval "${approval.id}" is already ${approval.status} and cannot transition to ${input.decision}.`,
    };
  }

  const actor = getLocalDeskPersona(input.actorId);
  const decisionNote =
    input.note?.trim() ||
    (input.decision === "approved"
      ? `Approved by ${actor.name} (${actor.roleLabel}).`
      : `Rejected by ${actor.name} (${actor.roleLabel}).`);
  const timestamp = nextDeterministicTimestamp(store.auditLog.length + 1);

  if (approval.targetType === "order") {
    const order = store.b2bOrders.find((o) => o.id === approval.targetId);
    if (!order) {
      return {
        ok: false,
        code: "NOT_FOUND",
        message: `Linked B2B order "${approval.targetId}" was not found.`,
      };
    }
    if (order.status !== "pending_approval") {
      return {
        ok: false,
        code: "INVALID_TRANSITION",
        message: `Linked B2B order "${order.id}" is already ${order.status}.`,
      };
    }
    order.status = input.decision === "approved" ? "approved" : "rejected";
    order.updatedAt = timestamp;
  } else if (approval.targetType === "retirement") {
    const retirement = store.retirements.find((r) => r.id === approval.targetId);
    if (!retirement) {
      return {
        ok: false,
        code: "NOT_FOUND",
        message: `Linked retirement "${approval.targetId}" was not found.`,
      };
    }
    if (retirement.status !== "pending_approval") {
      return {
        ok: false,
        code: "INVALID_TRANSITION",
        message: `Linked retirement "${retirement.id}" is already ${retirement.status}.`,
      };
    }
    const batch = store.creditBatches.find((b) => b.id === retirement.batchId);
    if (!batch) {
      return {
        ok: false,
        code: "NOT_FOUND",
        message: `Linked credit batch "${retirement.batchId}" was not found.`,
      };
    }
    if (input.decision === "approved") {
      if (batch.availableTonnes < retirement.tonnes) {
        return {
          ok: false,
          code: "INSUFFICIENT_TONNES",
          message: `Batch "${batch.id}" has ${batch.availableTonnes} available tCO2e, fewer than ${retirement.tonnes} requested.`,
        };
      }
      batch.availableTonnes -= retirement.tonnes;
      batch.retiredTonnes += retirement.tonnes;
      if (batch.availableTonnes === 0) {
        batch.status = "depleted";
      }
      retirement.status = "retired";
      retirement.retiredAt = timestamp;
    } else {
      retirement.status = "rejected";
    }
  } else if (approval.targetType === "mrv_round") {
    const round = store.mrvRounds.find((m) => m.id === approval.targetId);
    if (!round) {
      return {
        ok: false,
        code: "NOT_FOUND",
        message: `Linked MRV round "${approval.targetId}" was not found.`,
      };
    }
    if (round.status !== "pending_review") {
      return {
        ok: false,
        code: "INVALID_TRANSITION",
        message: `Linked MRV round "${round.id}" is already ${round.status}.`,
      };
    }
    round.status = input.decision === "approved" ? "verified" : "flagged";
  }

  const previousState = approval.status;
  approval.status = input.decision;
  approval.decidedBy = actor.name;
  approval.decidedAt = timestamp;
  approval.decisionNote = decisionNote;

  const auditEntry = appendAuditEntry(store, {
    actor,
    action: input.decision === "approved" ? "approval_approved" : "approval_rejected",
    entityType: "approval",
    entityId: approval.id,
    previousState,
    nextState: approval.status,
    note: `${approval.title}: ${decisionNote}`,
    evidenceIds: approval.evidenceIds,
  });

  return {
    ok: true,
    approval: deepClone(approval),
    auditEntry: deepClone(auditEntry),
  };
}

/**
 * Direct order approval/rejection mutation for B2B order screens.
 */
export async function decideOrder(input: {
  orderId: string;
  decision: "approved" | "rejected";
  note?: string;
  actorId?: string;
}): Promise<OrderMutationResult> {
  const store = getStore();
  const order = store.b2bOrders.find((o) => o.id === input.orderId);
  if (!order) {
    return { ok: false, code: "NOT_FOUND", message: `Order "${input.orderId}" was not found.` };
  }
  if (order.status !== "pending_approval") {
    return {
      ok: false,
      code: "INVALID_TRANSITION",
      message: `Order "${order.id}" is already ${order.status} and cannot transition to ${input.decision}.`,
    };
  }

  const actor = getLocalDeskPersona(input.actorId);
  const previousState = order.status;
  const timestamp = nextDeterministicTimestamp(store.auditLog.length + 1);
  const note =
    input.note?.trim() ||
    `Order ${order.orderNumber} ${input.decision} by ${actor.name} (${actor.roleLabel}).`;

  order.status = input.decision;
  order.updatedAt = timestamp;

  const linkedApproval = store.approvals.find(
    (a) => a.targetType === "order" && a.targetId === order.id && a.status === "pending",
  );
  if (linkedApproval) {
    linkedApproval.status = input.decision;
    linkedApproval.decidedBy = actor.name;
    linkedApproval.decidedAt = timestamp;
    linkedApproval.decisionNote = note;
  }

  const auditEntry = appendAuditEntry(store, {
    actor,
    action: input.decision === "approved" ? "order_approved" : "order_rejected",
    entityType: "order",
    entityId: order.id,
    previousState,
    nextState: order.status,
    note,
    evidenceIds: order.evidenceIds,
  });

  return {
    ok: true,
    order: deepClone(order),
    auditEntry: deepClone(auditEntry),
  };
}

/**
 * Direct retirement approval/rejection mutation for retirement screens.
 */
export async function decideRetirement(input: {
  retirementId: string;
  decision: "approved" | "rejected";
  note?: string;
  actorId?: string;
}): Promise<RetirementMutationResult> {
  const store = getStore();
  const retirement = store.retirements.find((r) => r.id === input.retirementId);
  if (!retirement) {
    return {
      ok: false,
      code: "NOT_FOUND",
      message: `Retirement "${input.retirementId}" was not found.`,
    };
  }
  if (retirement.status !== "pending_approval") {
    return {
      ok: false,
      code: "INVALID_TRANSITION",
      message: `Retirement "${retirement.id}" is already ${retirement.status}.`,
    };
  }

  const batch = store.creditBatches.find((b) => b.id === retirement.batchId);
  if (!batch) {
    return {
      ok: false,
      code: "NOT_FOUND",
      message: `Credit batch "${retirement.batchId}" was not found.`,
    };
  }

  if (input.decision === "approved" && batch.availableTonnes < retirement.tonnes) {
    return {
      ok: false,
      code: "INSUFFICIENT_TONNES",
      message: `Batch "${batch.id}" has ${batch.availableTonnes} available tCO2e, fewer than ${retirement.tonnes} requested.`,
    };
  }

  const actor = getLocalDeskPersona(input.actorId);
  const previousState = retirement.status;
  const timestamp = nextDeterministicTimestamp(store.auditLog.length + 1);
  const note =
    input.note?.trim() ||
    `Retirement ${retirement.certificateCode} ${input.decision} by ${actor.name} (${actor.roleLabel}).`;

  if (input.decision === "approved") {
    batch.availableTonnes -= retirement.tonnes;
    batch.retiredTonnes += retirement.tonnes;
    if (batch.availableTonnes === 0) {
      batch.status = "depleted";
    }
    retirement.status = "retired";
    retirement.retiredAt = timestamp;
  } else {
    retirement.status = "rejected";
  }

  const linkedApproval = store.approvals.find(
    (a) => a.targetType === "retirement" && a.targetId === retirement.id && a.status === "pending",
  );
  if (linkedApproval) {
    linkedApproval.status = input.decision;
    linkedApproval.decidedBy = actor.name;
    linkedApproval.decidedAt = timestamp;
    linkedApproval.decisionNote = note;
  }

  const auditEntry = appendAuditEntry(store, {
    actor,
    action: input.decision === "approved" ? "retirement_approved" : "retirement_rejected",
    entityType: "retirement",
    entityId: retirement.id,
    previousState,
    nextState: retirement.status,
    note,
    evidenceIds: retirement.evidenceIds,
  });

  return {
    ok: true,
    retirement: deepClone(retirement),
    batch: deepClone(batch),
    auditEntry: deepClone(auditEntry),
  };
}

/**
 * Direct MRV round verification/flagging mutation for MRV review screens.
 */
export async function decideMrvRound(input: {
  mrvRoundId: string;
  decision: "verified" | "flagged";
  note?: string;
  actorId?: string;
}): Promise<MrvMutationResult> {
  const store = getStore();
  const round = store.mrvRounds.find((m) => m.id === input.mrvRoundId);
  if (!round) {
    return {
      ok: false,
      code: "NOT_FOUND",
      message: `MRV round "${input.mrvRoundId}" was not found.`,
    };
  }
  if (round.status !== "pending_review") {
    return {
      ok: false,
      code: "INVALID_TRANSITION",
      message: `MRV round "${round.id}" is already ${round.status}.`,
    };
  }

  const actor = getLocalDeskPersona(input.actorId);
  const previousState = round.status;
  const timestamp = nextDeterministicTimestamp(store.auditLog.length + 1);
  const note =
    input.note?.trim() ||
    `MRV round ${round.id} marked ${input.decision} by ${actor.name} (${actor.roleLabel}).`;

  round.status = input.decision;

  const linkedApproval = store.approvals.find(
    (a) => a.targetType === "mrv_round" && a.targetId === round.id && a.status === "pending",
  );
  if (linkedApproval) {
    linkedApproval.status = input.decision === "verified" ? "approved" : "rejected";
    linkedApproval.decidedBy = actor.name;
    linkedApproval.decidedAt = timestamp;
    linkedApproval.decisionNote = note;
  }

  const auditEntry = appendAuditEntry(store, {
    actor,
    action: input.decision === "verified" ? "mrv_verified" : "mrv_flagged",
    entityType: "mrv_round",
    entityId: round.id,
    previousState,
    nextState: round.status,
    note,
    evidenceIds: round.evidenceIds,
  });

  return {
    ok: true,
    mrvRound: deepClone(round),
    auditEntry: deepClone(auditEntry),
  };
}

export type {
  ApprovalRequest,
  ApprovalStatus,
  ApprovalTargetType,
  AuditAction,
  AuditEntityType,
  AuditLogEntry,
  B2BOrder,
  B2BOrderStatus,
  CreditBatch,
  CreditBatchStatus,
  CreditRegistry,
  EmissionsInventory,
  EmissionsScope,
  EvidenceKind,
  InventoryStatus,
  LocalDeskPersona,
  MrvRound,
  MrvRoundStatus,
  PartnerAccount,
  PartnerAccountType,
  PartnerKycStatus,
  RetirementRecord,
  RetirementStatus,
  SeedIntegrityReport,
  SourceEvidence,
  TrackedFigure,
  VerdoLedgerState,
};
