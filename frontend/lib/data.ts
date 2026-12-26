"use client";

import { useEffect, useSyncExternalStore } from "react";
import {
  SEED_LEDGER,
  type ApprovalStatus,
  type AuditLogEntry,
  type EvidenceDomain,
  type EvidenceRecord,
  type LedgerApproval,
  type LedgerEntityType,
  type SyntheticLedgerState,
} from "@/lib/seed";

export type {
  ApprovalStatus,
  AuditLogEntry,
  CreditBatch,
  CreditBatchStatus,
  EvidenceDocument,
  EvidenceDomain,
  EvidenceRecord,
  KpiMetric,
  LedgerApproval,
  LedgerEntityType,
  RegistryStandard,
  SyntheticLedgerState,
} from "@/lib/seed";

const STORAGE_KEY = "verdo:synthetic-ledger:v1";

function cloneLedger(source: SyntheticLedgerState): SyntheticLedgerState {
  const cloned: SyntheticLedgerState = {
    version: source.version,
    kpis: source.kpis.map((k) => ({ ...k })),
    batches: source.batches.map((b) => ({ ...b })),
    approvals: source.approvals.map((a) => ({ ...a, evidenceIds: [...a.evidenceIds] })),
    evidence: source.evidence.map((e) => ({
      ...e,
      documents: e.documents.map((d) => ({ ...d })),
      relatedEvidenceIds: [...e.relatedEvidenceIds],
    })),
    auditLog: source.auditLog.map((entry) =>
      Object.freeze({
        ...entry,
        evidenceIds: Object.freeze([...entry.evidenceIds]),
      }),
    ),
    standlyActionStatuses: { ...source.standlyActionStatuses },
  };
  return cloned;
}

const SERVER_SNAPSHOT: SyntheticLedgerState = cloneLedger(SEED_LEDGER);

let state: SyntheticLedgerState = cloneLedger(SEED_LEDGER);
let storageHydrated = false;
let lastStorageError: string | null = null;
const listeners = new Set<() => void>();

function emitChange() {
  for (const listener of listeners) {
    listener();
  }
}

function persistToSessionStorage(nextState: SyntheticLedgerState) {
  if (typeof window === "undefined") return;
  try {
    window.sessionStorage.setItem(STORAGE_KEY, JSON.stringify(nextState));
    lastStorageError = null;
  } catch (err) {
    lastStorageError = err instanceof Error ? err.message : "Could not persist synthetic ledger to sessionStorage";
  }
}

export function hydrateLedgerFromStorage() {
  if (typeof window === "undefined" || storageHydrated) return;
  storageHydrated = true;
  try {
    const raw = window.sessionStorage.getItem(STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as Partial<SyntheticLedgerState>;
    if (
      parsed &&
      parsed.version === SEED_LEDGER.version &&
      Array.isArray(parsed.approvals) &&
      Array.isArray(parsed.auditLog) &&
      Array.isArray(parsed.batches) &&
      Array.isArray(parsed.evidence) &&
      Array.isArray(parsed.kpis)
    ) {
      state = cloneLedger({
        version: SEED_LEDGER.version,
        kpis: parsed.kpis,
        batches: parsed.batches,
        approvals: parsed.approvals,
        evidence: parsed.evidence,
        auditLog: parsed.auditLog,
        standlyActionStatuses: parsed.standlyActionStatuses ?? {},
      });
      lastStorageError = null;
      emitChange();
    }
  } catch {
    lastStorageError = "Session ledger storage was unreadable; restored deterministic seed baseline.";
    state = cloneLedger(SEED_LEDGER);
    emitChange();
  }
}

export function subscribeLedger(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function getLedgerSnapshot(): SyntheticLedgerState {
  return state;
}

export function getServerLedgerSnapshot(): SyntheticLedgerState {
  return SERVER_SNAPSHOT;
}

export function getLedgerStorageError(): string | null {
  return lastStorageError;
}

export function useLedger(): SyntheticLedgerState {
  useEffect(() => {
    hydrateLedgerFromStorage();
  }, []);
  return useSyncExternalStore(subscribeLedger, getLedgerSnapshot, getServerLedgerSnapshot);
}

function nextAuditId(existing: readonly AuditLogEntry[]): string {
  const num = existing.length + 1;
  return `AUD-2026-${String(num).padStart(4, "0")}`;
}

export type DecisionResult =
  | { ok: true; auditEntry: AuditLogEntry }
  | { ok: false; error: string };

/**
 * Updates a Verdo ledger approval item and appends an immutable AuditLogEntry.
 * Never performs any live HTTP or registry API call.
 */
export function decideApproval(input: {
  id: string;
  decision: "approved" | "rejected";
  actor?: string;
}): DecisionResult {
  hydrateLedgerFromStorage();
  const target = state.approvals.find((a) => a.id === input.id);
  if (!target) {
    return { ok: false, error: `Approval item ${input.id} was not found in the synthetic ledger.` };
  }
  if (target.status !== "proposed") {
    return { ok: false, error: `Approval item ${input.id} is already ${target.status}.` };
  }

  const timestamp = new Date().toISOString();
  const actor = input.actor?.trim() || "Meera Deshmukh (Carbon Ops)";
  const beforeStatus = target.status;
  const afterStatus: ApprovalStatus = input.decision;
  const action = input.decision === "approved" ? "approve" : "reject";

  const auditEntry: AuditLogEntry = Object.freeze({
    id: nextAuditId(state.auditLog),
    actor,
    timestamp,
    entityId: target.entityId,
    entityType: target.entityType,
    action,
    beforeStatus,
    afterStatus,
    evidenceIds: Object.freeze([...target.evidenceIds]),
    summary: `${action === "approve" ? "Approved" : "Rejected"} ${target.title} (${target.entityId}).`,
  });

  const nextApprovals: LedgerApproval[] = state.approvals.map((a) =>
    a.id === target.id
      ? {
          ...a,
          status: afterStatus,
          decidedBy: actor,
          decidedAt: timestamp,
        }
      : a,
  );

  // Reflect approved MRV or retirement transitions in synthetic batches
  const nextBatches = state.batches.map((b) => {
    if (input.decision === "approved" && target.entityId === "MRV-2026-R4" && b.status === "under_mrv") {
      return { ...b, status: "available" as const };
    }
    if (input.decision === "approved" && target.entityId === "RET-2026-091" && b.id === "CB-VCS-2024-01") {
      return { ...b, availableTco2e: Math.max(0, b.availableTco2e - (target.amountTco2e ?? 0)) };
    }
    return b;
  });

  state = {
    ...state,
    approvals: nextApprovals,
    batches: nextBatches,
    auditLog: [...state.auditLog, auditEntry],
  };

  persistToSessionStorage(state);
  emitChange();
  return { ok: true, auditEntry };
}

/**
 * Records an approval/rejection decision for a Standly Action item in the synthetic ledger
 * without calling `/api/actions/{id}/decision`, appending an immutable AuditLogEntry.
 */
export function decideStandlyAction(input: {
  id: number;
  decision: "approved" | "rejected";
  beforeStatus: string;
  description: string;
  targetName?: string | null;
  insightId?: string | null;
  actor?: string;
}): DecisionResult {
  hydrateLedgerFromStorage();
  const key = String(input.id);
  const existing = state.standlyActionStatuses[key];
  if (existing) {
    return { ok: false, error: `Action #${input.id} was already ${existing.state}.` };
  }

  const timestamp = new Date().toISOString();
  const actor = input.actor?.trim() || "Tech Lead (Synthetic Ledger)";
  const action = input.decision === "approved" ? "approve" : "reject";
  const entityId = `ACT-${input.id}`;
  const evidenceIds = input.insightId ? [`EV-EM-2026-Q4`] : [`EV-RT-2026-089`];

  const auditEntry: AuditLogEntry = Object.freeze({
    id: nextAuditId(state.auditLog),
    actor,
    timestamp,
    entityId,
    entityType: "action" as LedgerEntityType,
    action,
    beforeStatus: input.beforeStatus,
    afterStatus: input.decision,
    evidenceIds: Object.freeze(evidenceIds),
    summary: `${action === "approve" ? "Approved" : "Rejected"} ${input.targetName ? `${input.targetName}: ` : ""}${input.description}`,
  });

  state = {
    ...state,
    auditLog: [...state.auditLog, auditEntry],
    standlyActionStatuses: {
      ...state.standlyActionStatuses,
      [key]: {
        state: input.decision,
        decidedBy: actor,
        decidedAt: timestamp,
        auditId: auditEntry.id,
      },
    },
  };

  persistToSessionStorage(state);
  emitChange();
  return { ok: true, auditEntry };
}

/**
 * Restores the deterministic `frontend/lib/seed.ts` baseline in memory and `sessionStorage`.
 */
export function resetLedger(): SyntheticLedgerState {
  state = cloneLedger(SEED_LEDGER);
  lastStorageError = null;
  if (typeof window !== "undefined") {
    try {
      window.sessionStorage.removeItem(STORAGE_KEY);
    } catch {
      // Ignore storage errors on reset.
    }
  }
  emitChange();
  return state;
}

export function getEvidenceById(id: string): EvidenceRecord | undefined {
  return state.evidence.find((e) => e.id === id);
}

export function listEvidence(domain?: EvidenceDomain): EvidenceRecord[] {
  if (!domain) return state.evidence;
  return state.evidence.filter((e) => e.domain === domain);
}
