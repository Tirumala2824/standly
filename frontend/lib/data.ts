import {
  DESK_DATE,
  DESK_OPERATOR,
  SEED_APPROVALS,
  SEED_AUDIT_LOG,
  SEED_BATCHES,
  SEED_EVIDENCE,
  SEED_INVENTORIES,
  SEED_MRV_ROUNDS,
  SEED_ORDERS,
  SEED_PARTNERS,
  SEED_RETIREMENTS,
  type ApprovalItem,
  type AuditEntry,
  type CreditBatch,
  type EvidenceRecord,
  type InventoryRecord,
  type MrvRound,
  type OrderRecord,
  type PartnerAccount,
  type RetirementRecord,
} from "./seed";

export type {
  ApprovalItem,
  AuditEntry,
  CreditBatch,
  EvidenceRecord,
  InventoryRecord,
  MrvRound,
  OrderRecord,
  PartnerAccount,
  RetirementRecord,
};

export { DESK_DATE, DESK_OPERATOR };

interface VerdoStore {
  approvals: ApprovalItem[];
  retirements: RetirementRecord[];
  auditLog: AuditEntry[];
}

const globalForVerdo = globalThis as unknown as { __verdoStore?: VerdoStore };

function getStore(): VerdoStore {
  if (!globalForVerdo.__verdoStore) {
    globalForVerdo.__verdoStore = {
      approvals: SEED_APPROVALS.map((item) => ({ ...item })),
      retirements: SEED_RETIREMENTS.map((item) => ({ ...item })),
      auditLog: SEED_AUDIT_LOG.map((item) => ({ ...item })),
    };
  }
  return globalForVerdo.__verdoStore;
}

export function formatTonnes(value: number): string {
  return `${new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 }).format(value)} tCO2e`;
}

export function formatUsd(value: number): string {
  return new Intl.NumberFormat("en-US", {
    style: "currency",
    currency: "USD",
    maximumFractionDigits: 0,
  }).format(value);
}

export function formatNumber(value: number, maxFractionDigits = 1): string {
  return new Intl.NumberFormat("en-US", { maximumFractionDigits: maxFractionDigits }).format(value);
}

export function readParam(
  params: Record<string, string | string[] | undefined>,
  key: string,
): string {
  const raw = params[key];
  if (Array.isArray(raw)) return (raw[0] ?? "").trim();
  return (raw ?? "").trim();
}

export interface ShellCounts {
  pendingApprovals: number;
  activeMrvRounds: number;
  openOrders: number;
  flaggedInventories: number;
}

export function getShellCounts(): ShellCounts {
  const store = getStore();
  return {
    pendingApprovals: store.approvals.filter((a) => a.status === "pending").length,
    activeMrvRounds: SEED_MRV_ROUNDS.filter((m) => m.status !== "verified").length,
    openOrders: SEED_ORDERS.filter((o) => o.status !== "settled").length,
    flaggedInventories: SEED_INVENTORIES.filter((i) => i.status === "flagged").length,
  };
}

export interface OverviewMetric {
  id: string;
  label: string;
  value: string;
  note: string;
  evidenceId: string;
  href: string;
  tone?: "neg" | "warn" | "pos" | "quiet";
}

export function getOverviewSummary() {
  const store = getStore();
  const totalEmissions = SEED_INVENTORIES.reduce((sum, r) => sum + r.tonnesCo2e, 0);
  const availableCredits = SEED_BATCHES.filter((b) => b.status !== "on_hold").reduce(
    (sum, b) => sum + b.availableTonnes,
    0,
  );
  const openOrdersList = SEED_ORDERS.filter((o) => o.status !== "settled");
  const openOrdersTonnes = openOrdersList.reduce((sum, o) => sum + o.tonnes, 0);
  const openOrdersUsd = openOrdersList.reduce((sum, o) => sum + o.totalUsd, 0);
  const pendingApprovals = store.approvals.filter((a) => a.status === "pending");
  const activeMrv = SEED_MRV_ROUNDS.filter((m) => m.status !== "verified");
  const retiredTonnes = store.retirements
    .filter((r) => r.status === "retired" || r.status === "submitted")
    .reduce((sum, r) => sum + r.tonnes, 0);

  const metrics: OverviewMetric[] = [
    {
      id: "emissions",
      label: "Tracked emissions (Q4)",
      value: formatTonnes(totalEmissions),
      note: "1 Scope 3 variance flagged",
      evidenceId: "EV-101",
      href: "/inventories",
      tone: "warn",
    },
    {
      id: "credits",
      label: "Available verified credits",
      value: formatTonnes(availableCredits),
      note: "4 active registries, 1 batch on hold",
      evidenceId: "EV-122",
      href: "/batches",
      tone: "pos",
    },
    {
      id: "orders",
      label: "Open B2B orders",
      value: `${openOrdersList.length} (${formatTonnes(openOrdersTonnes)})`,
      note: `${formatUsd(openOrdersUsd)} contracted value`,
      evidenceId: "EV-111",
      href: "/orders",
    },
    {
      id: "approvals",
      label: "Pending approvals",
      value: String(pendingApprovals.length),
      note: pendingApprovals.length > 0 ? "Retirement RET-7104 due today" : "Queue cleared",
      evidenceId: pendingApprovals[0]?.evidenceId ?? "EV-115",
      href: "/approvals",
      tone: pendingApprovals.length > 0 ? "neg" : "pos",
    },
    {
      id: "mrv",
      label: "Active MRV rounds",
      value: String(activeMrv.length),
      note: "1 canopy anomaly under audit",
      evidenceId: "EV-120",
      href: "/mrv",
      tone: "warn",
    },
    {
      id: "retirements",
      label: "Retired & submitted",
      value: formatTonnes(retiredTonnes),
      note: "Registry serials reconciled",
      evidenceId: "EV-116",
      href: "/retirements",
      tone: "pos",
    },
  ];

  return {
    deskDate: DESK_DATE,
    operator: DESK_OPERATOR,
    metrics,
    pendingApprovals,
    activeMrv,
    openOrders: openOrdersList,
    recentAudit: store.auditLog.slice(0, 5),
  };
}

export function queryInventories(filters: {
  q?: string;
  scope?: string;
  status?: string;
  period?: string;
}) {
  const q = (filters.q ?? "").toLowerCase();
  const rows = SEED_INVENTORIES.filter((item) => {
    if (filters.scope && filters.scope !== "all" && item.scope !== filters.scope) return false;
    if (filters.status && filters.status !== "all" && item.status !== filters.status) return false;
    if (filters.period && filters.period !== "all" && item.period !== filters.period) return false;
    if (q) {
      const hay = `${item.id} ${item.facility} ${item.region} ${item.category} ${item.methodology} ${item.owner}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return {
    rows,
    totalCount: SEED_INVENTORIES.length,
    totalTonnes: rows.reduce((sum, r) => sum + r.tonnesCo2e, 0),
    scopes: ["Scope 1", "Scope 2", "Scope 3"],
    statuses: ["verified", "pending_review", "flagged"],
    periods: ["2026-Q4"],
  };
}

export function queryBatches(filters: {
  q?: string;
  registry?: string;
  methodology?: string;
  status?: string;
}) {
  const q = (filters.q ?? "").toLowerCase();
  const rows = SEED_BATCHES.filter((item) => {
    if (filters.registry && filters.registry !== "all" && item.registry !== filters.registry) return false;
    if (filters.methodology && filters.methodology !== "all" && item.methodology !== filters.methodology) return false;
    if (filters.status && filters.status !== "all" && item.status !== filters.status) return false;
    if (q) {
      const hay = `${item.id} ${item.projectName} ${item.registry} ${item.methodology} ${item.country} ${item.vintage}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return {
    rows,
    totalCount: SEED_BATCHES.length,
    availableTonnes: rows.reduce((sum, r) => sum + r.availableTonnes, 0),
    registries: Array.from(new Set(SEED_BATCHES.map((b) => b.registry))),
    methodologies: Array.from(new Set(SEED_BATCHES.map((b) => b.methodology))),
    statuses: ["available", "low_stock", "on_hold", "allocated", "retired"],
  };
}

export function queryOrders(filters: { q?: string; status?: string; registry?: string }) {
  const q = (filters.q ?? "").toLowerCase();
  const rows = SEED_ORDERS.filter((item) => {
    if (filters.status && filters.status !== "all" && item.status !== filters.status) return false;
    if (filters.registry && filters.registry !== "all" && item.registry !== filters.registry) return false;
    if (q) {
      const hay = `${item.id} ${item.partnerName} ${item.batchId} ${item.registry} ${item.deliveryQuarter} ${item.deskOwner}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return {
    rows,
    totalCount: SEED_ORDERS.length,
    totalTonnes: rows.reduce((sum, r) => sum + r.tonnes, 0),
    totalUsd: rows.reduce((sum, r) => sum + r.totalUsd, 0),
    statuses: ["open", "allocated", "pending_settlement", "settled", "on_hold"],
    registries: Array.from(new Set(SEED_ORDERS.map((o) => o.registry))),
  };
}

export function queryRetirements(filters: { q?: string; status?: string; registry?: string }) {
  const store = getStore();
  const q = (filters.q ?? "").toLowerCase();
  const rows = store.retirements.filter((item) => {
    if (filters.status && filters.status !== "all" && item.status !== filters.status) return false;
    if (filters.registry && filters.registry !== "all" && item.registry !== filters.registry) return false;
    if (q) {
      const hay = `${item.id} ${item.beneficiary} ${item.batchId} ${item.serialRange} ${item.reason} ${item.certificateRef}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return {
    rows,
    totalCount: store.retirements.length,
    totalTonnes: rows.reduce((sum, r) => sum + r.tonnes, 0),
    statuses: ["pending_approval", "submitted", "retired", "held"],
    registries: Array.from(new Set(store.retirements.map((r) => r.registry))),
  };
}

export function queryMrvRounds(filters: { q?: string; status?: string; verifier?: string }) {
  const q = (filters.q ?? "").toLowerCase();
  const rows = SEED_MRV_ROUNDS.filter((item) => {
    if (filters.status && filters.status !== "all" && item.status !== filters.status) return false;
    if (filters.verifier && filters.verifier !== "all" && item.verifier !== filters.verifier) return false;
    if (q) {
      const hay = `${item.id} ${item.projectName} ${item.batchId} ${item.verifier} ${item.method} ${item.cycle}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return {
    rows,
    totalCount: SEED_MRV_ROUNDS.length,
    statuses: ["active", "verification_due", "verified", "flagged"],
    verifiers: Array.from(new Set(SEED_MRV_ROUNDS.map((m) => m.verifier))),
  };
}

export function queryPartners(filters: { q?: string; type?: string; status?: string }) {
  const q = (filters.q ?? "").toLowerCase();
  const rows = SEED_PARTNERS.filter((item) => {
    if (filters.type && filters.type !== "all" && item.type !== filters.type) return false;
    if (filters.status && filters.status !== "all" && item.status !== filters.status) return false;
    if (q) {
      const hay = `${item.id} ${item.name} ${item.region} ${item.registryAccount} ${item.deskLead}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return {
    rows,
    totalCount: SEED_PARTNERS.length,
    totalContractedTonnes: rows.reduce((sum, r) => sum + r.contractedTonnes, 0),
    types: ["buyer", "developer", "verifier"],
    statuses: ["active", "review_due", "onboarding"],
  };
}

export function queryApprovals(filters: { q?: string; status?: string; kind?: string }) {
  const store = getStore();
  const q = (filters.q ?? "").toLowerCase();
  const rows = store.approvals.filter((item) => {
    if (filters.status && filters.status !== "all" && item.status !== filters.status) return false;
    if (filters.kind && filters.kind !== "all" && item.kind !== filters.kind) return false;
    if (q) {
      const hay = `${item.id} ${item.title} ${item.targetId} ${item.counterparty} ${item.requestor} ${item.summary}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return {
    rows,
    totalCount: store.approvals.length,
    pendingCount: store.approvals.filter((a) => a.status === "pending").length,
    statuses: ["pending", "approved", "held"],
    kinds: ["retirement", "order_allocation", "mrv_signoff", "inventory_lock"],
  };
}

export function queryAuditLog(filters: { q?: string; action?: string; actor?: string }) {
  const store = getStore();
  const q = (filters.q ?? "").toLowerCase();
  const rows = store.auditLog.filter((item) => {
    if (filters.action && filters.action !== "all" && item.action !== filters.action) return false;
    if (filters.actor && filters.actor !== "all" && item.actor !== filters.actor) return false;
    if (q) {
      const hay = `${item.id} ${item.actor} ${item.targetId} ${item.targetType} ${item.summary} ${item.evidenceId}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  return {
    rows,
    totalCount: store.auditLog.length,
    actions: Array.from(new Set(store.auditLog.map((e) => e.action))),
    actors: Array.from(new Set(store.auditLog.map((e) => e.actor))),
  };
}

export function getEvidenceById(id: string): {
  evidence: EvidenceRecord;
  auditEntries: AuditEntry[];
} | null {
  const evidence = SEED_EVIDENCE.find((item) => item.id.toUpperCase() === id.toUpperCase());
  if (!evidence) return null;
  const store = getStore();
  const auditEntries = store.auditLog.filter(
    (entry) =>
      entry.evidenceId === evidence.id ||
      evidence.relatedIds.includes(entry.targetId),
  );
  return { evidence, auditEntries };
}

export function getAllEvidenceIds(): string[] {
  return SEED_EVIDENCE.map((e) => e.id);
}

export function submitApprovalDecision(params: {
  approvalId: string;
  decision: "approved" | "held";
  note: string;
  reviewer?: string;
}): { approval: ApprovalItem; auditEntry: AuditEntry } | null {
  const store = getStore();
  const approval = store.approvals.find((a) => a.id === params.approvalId);
  if (!approval) return null;

  const reviewer = params.reviewer?.trim() || DESK_OPERATOR.name;
  const nowIso = `${DESK_DATE} 08:15 UTC`;
  const trimmedNote = params.note.trim() || (params.decision === "approved" ? "Verified against source evidence." : "Held for additional evidence review.");

  approval.status = params.decision;
  approval.decisionNote = trimmedNote;
  approval.decidedBy = reviewer;
  approval.decidedAt = nowIso;

  if (approval.kind === "retirement") {
    const linked = store.retirements.find((r) => r.id === approval.targetId);
    if (linked) {
      linked.status = params.decision === "approved" ? "submitted" : "held";
      linked.certificateRef =
        params.decision === "approved" ? `PURO-SUB-${linked.id}` : "Held by desk lead";
    }
  }

  const nextAuditNum = 500 + store.auditLog.length + 1;
  const auditEntry: AuditEntry = {
    id: `AUD-${nextAuditNum}`,
    timestamp: nowIso,
    actor: reviewer,
    role: DESK_OPERATOR.role,
    action: params.decision === "approved" ? "approval_approved" : "approval_held",
    targetType: approval.kind === "retirement" ? "Retirement" : approval.kind === "order_allocation" ? "B2B Order" : "MRV Round",
    targetId: approval.targetId,
    summary: `${params.decision === "approved" ? "Approved" : "Held"} ${approval.id} (${approval.targetId}, ${formatTonnes(approval.tonnes)}): ${trimmedNote}`,
    hash: `sha256:${approval.id.toLowerCase().replace(/[^a-z0-9]/g, "")}..${nextAuditNum}`,
    evidenceId: approval.evidenceId,
  };

  store.auditLog.unshift(auditEntry);
  return { approval: { ...approval }, auditEntry };
}

export interface AskAnswer {
  query: string;
  headline: string;
  findings: { text: string; evidenceId: string; metric: string }[];
  citations: EvidenceRecord[];
}

export function answerDeskQuestion(rawQuery: string): AskAnswer {
  const query = rawQuery.trim();
  const q = query.toLowerCase();
  const store = getStore();

  const matchedEvidence = new Map<string, EvidenceRecord>();
  const findings: { text: string; evidenceId: string; metric: string }[] = [];

  const addEvidence = (id: string) => {
    const rec = SEED_EVIDENCE.find((e) => e.id === id);
    if (rec) matchedEvidence.set(rec.id, rec);
  };

  if (!q || q.includes("approval") || q.includes("pending") || q.includes("retire")) {
    const pending = store.approvals.filter((a) => a.status === "pending");
    for (const item of pending) {
      findings.push({
        text: `${item.id}: ${item.title} (${item.counterparty})`,
        evidenceId: item.evidenceId,
        metric: formatTonnes(item.tonnes),
      });
      addEvidence(item.evidenceId);
    }
  }

  if (!q || q.includes("batch") || q.includes("credit") || q.includes("verra") || q.includes("puro") || q.includes("biochar") || q.includes("hold")) {
    for (const batch of SEED_BATCHES) {
      if (
        !q ||
        q.includes("batch") ||
        q.includes("credit") ||
        batch.registry.toLowerCase().includes(q) ||
        batch.methodology.toLowerCase().includes(q) ||
        batch.projectName.toLowerCase().includes(q) ||
        (q.includes("hold") && batch.status === "on_hold")
      ) {
        findings.push({
          text: `${batch.id} (${batch.registry}, ${batch.methodology}) — status: ${batch.status.replace("_", " ")}`,
          evidenceId: batch.evidenceId,
          metric: formatTonnes(batch.availableTonnes),
        });
        addEvidence(batch.evidenceId);
      }
    }
  }

  if (q.includes("emission") || q.includes("scope") || q.includes("inventory") || q.includes("flag")) {
    for (const inv of SEED_INVENTORIES) {
      findings.push({
        text: `${inv.id} ${inv.facility} (${inv.scope}, ${inv.status.replace("_", " ")})`,
        evidenceId: inv.evidenceId,
        metric: formatTonnes(inv.tonnesCo2e),
      });
      addEvidence(inv.evidenceId);
    }
  }

  if (q.includes("mrv") || q.includes("anomal") || q.includes("mangrove") || q.includes("verifier")) {
    for (const round of SEED_MRV_ROUNDS) {
      findings.push({
        text: `${round.id} ${round.projectName} (${round.verifier}, ${round.status.replace("_", " ")})`,
        evidenceId: round.evidenceId,
        metric: `${formatNumber(round.confidencePct)}%`,
      });
      addEvidence(round.evidenceId);
    }
  }

  if (q.includes("order") || q.includes("b2b") || q.includes("buyer") || q.includes("nordic") || q.includes("helios")) {
    for (const order of SEED_ORDERS) {
      findings.push({
        text: `${order.id} ${order.partnerName} (${order.batchId}, ${order.status.replace("_", " ")})`,
        evidenceId: order.evidenceId,
        metric: formatUsd(order.totalUsd),
      });
      addEvidence(order.evidenceId);
    }
  }

  if (findings.length === 0 && q) {
    for (const ev of SEED_EVIDENCE) {
      const hay = `${ev.id} ${ev.title} ${ev.issuer} ${ev.methodology} ${ev.excerpt}`.toLowerCase();
      if (hay.includes(q)) {
        findings.push({
          text: `${ev.title} (${ev.issuer})`,
          evidenceId: ev.id,
          metric: ev.metricValue,
        });
        addEvidence(ev.id);
      }
    }
  }

  const uniqueFindings = findings.slice(0, 6);
  const citations = Array.from(matchedEvidence.values()).slice(0, 6);

  const headline =
    uniqueFindings.length === 0
      ? `No seeded desk records matched "${query}".`
      : query
        ? `Found ${uniqueFindings.length} grounded desk record${uniqueFindings.length === 1 ? "" : "s"} for "${query}".`
        : `Morning desk brief: ${store.approvals.filter((a) => a.status === "pending").length} pending approvals, 1 flagged MRV round, and 34,320 tCO2e available verified credits.`;

  return {
    query,
    headline,
    findings: uniqueFindings,
    citations,
  };
}
