/**
 * Deterministic baseline synthetic ledger for Verdo offline desk workflows.
 *
 * All IDs, figures, and timestamps are fixed constants so server-rendered totals
 * never drift across reloads and every reported number resolves to at least one
 * SourceEvidence record.
 */

export type VerdoPermission =
  | "ledger:read"
  | "approvals:decide"
  | "orders:approve"
  | "retirements:approve"
  | "mrv:verify"
  | "audit:read";

export type LocalDeskRole =
  | "desk_lead"
  | "operations_analyst"
  | "mrv_verifier"
  | "compliance_auditor";

export interface LocalDeskPersona {
  id: string;
  name: string;
  title: string;
  role: LocalDeskRole;
  roleLabel: string;
  desk: string;
  email: string;
  permissions: VerdoPermission[];
}

export type EvidenceKind =
  | "emission_factor"
  | "registry_certificate"
  | "mrv_report"
  | "invoice"
  | "audit_memo"
  | "meter_reading"
  | "retirement_receipt";

export interface SourceEvidence {
  id: string;
  title: string;
  kind: EvidenceKind;
  sourceSystem: string;
  referenceCode: string;
  capturedAt: string;
  verifiedBy: string;
  summary: string;
  checksum: string;
}

export type PartnerAccountType =
  | "enterprise_buyer"
  | "project_developer"
  | "registry_custodian";

export type PartnerKycStatus = "verified" | "pending_review" | "restricted";

export interface PartnerAccount {
  id: string;
  name: string;
  accountType: PartnerAccountType;
  region: string;
  kycStatus: PartnerKycStatus;
  creditLimitUsd: number;
  contactEmail: string;
  createdAt: string;
  evidenceIds: string[];
}

export type EmissionsScope = "scope_1" | "scope_2" | "scope_3";
export type InventoryStatus = "verified" | "in_review" | "draft";

export interface EmissionsInventory {
  id: string;
  reportingPeriod: string;
  facility: string;
  region: string;
  scope: EmissionsScope;
  category: string;
  tonnesCo2e: number;
  methodology: string;
  status: InventoryStatus;
  updatedAt: string;
  evidenceIds: string[];
}

export type CreditRegistry = "Verra VCS" | "Gold Standard" | "Puro.earth" | "Isometric";
export type CreditBatchStatus = "active" | "reserved" | "depleted" | "on_hold";

export interface CreditBatch {
  id: string;
  projectName: string;
  registry: CreditRegistry;
  methodology: string;
  vintageYear: number;
  region: string;
  developerPartnerId: string;
  totalTonnes: number;
  availableTonnes: number;
  retiredTonnes: number;
  unitPriceUsd: number;
  status: CreditBatchStatus;
  issuedAt: string;
  evidenceIds: string[];
}

export type B2BOrderStatus = "pending_approval" | "approved" | "settled" | "rejected";

export interface B2BOrder {
  id: string;
  orderNumber: string;
  partnerId: string;
  batchId: string;
  tonnes: number;
  unitPriceUsd: number;
  totalUsd: number;
  status: B2BOrderStatus;
  requestedBy: string;
  createdAt: string;
  updatedAt: string;
  evidenceIds: string[];
}

export type RetirementStatus = "pending_approval" | "retired" | "rejected";

export interface RetirementRecord {
  id: string;
  certificateCode: string;
  batchId: string;
  partnerId: string;
  orderId: string | null;
  beneficiaryName: string;
  tonnes: number;
  status: RetirementStatus;
  claimPeriod: string;
  requestedAt: string;
  retiredAt: string | null;
  evidenceIds: string[];
}

export type MrvRoundStatus = "pending_review" | "verified" | "flagged";

export interface MrvRound {
  id: string;
  batchId: string;
  roundNumber: number;
  verifierOrg: string;
  measuredTonnes: number;
  uncertaintyPct: number;
  status: MrvRoundStatus;
  monitoringPeriod: string;
  submittedAt: string;
  evidenceIds: string[];
}

export type ApprovalTargetType = "order" | "retirement" | "mrv_round";
export type ApprovalStatus = "pending" | "approved" | "rejected";

export interface ApprovalRequest {
  id: string;
  targetType: ApprovalTargetType;
  targetId: string;
  title: string;
  summary: string;
  impactTonnes: number;
  impactUsd: number | null;
  status: ApprovalStatus;
  requestedBy: string;
  requestedAt: string;
  decidedBy: string | null;
  decidedAt: string | null;
  decisionNote: string | null;
  evidenceIds: string[];
}

export type AuditAction =
  | "seed_initialized"
  | "approval_approved"
  | "approval_rejected"
  | "order_approved"
  | "order_rejected"
  | "retirement_approved"
  | "retirement_rejected"
  | "mrv_verified"
  | "mrv_flagged";

export type AuditEntityType =
  | "ledger"
  | "order"
  | "retirement"
  | "mrv_round"
  | "approval"
  | "batch"
  | "inventory";

export interface AuditLogEntry {
  readonly id: string;
  readonly sequence: number;
  readonly timestamp: string;
  readonly actorId: string;
  readonly actorName: string;
  readonly actorRole: string;
  readonly action: AuditAction;
  readonly entityType: AuditEntityType;
  readonly entityId: string;
  readonly previousState: string | null;
  readonly nextState: string;
  readonly note: string;
  readonly evidenceIds: readonly string[];
}

export interface TrackedFigure {
  value: number;
  unit: string;
  evidenceIds: string[];
}

export interface VerdoLedgerState {
  seedVersion: string;
  asOf: string;
  personas: LocalDeskPersona[];
  sourceEvidence: SourceEvidence[];
  partnerAccounts: PartnerAccount[];
  emissionsInventories: EmissionsInventory[];
  creditBatches: CreditBatch[];
  b2bOrders: B2BOrder[];
  retirements: RetirementRecord[];
  mrvRounds: MrvRound[];
  approvals: ApprovalRequest[];
  auditLog: AuditLogEntry[];
}

export interface SeedIntegrityReport {
  valid: boolean;
  errors: string[];
  evidenceCount: number;
  checkedReferences: number;
}

export const SEED_VERSION = "verdo-2026.03.1";
export const SEED_AS_OF = "2026-03-20T09:00:00Z";
export const DEFAULT_PERSONA_ID = "persona-desk-lead";

export const LOCAL_DESK_PERSONAS: readonly LocalDeskPersona[] = [
  {
    id: "persona-desk-lead",
    name: "Elena Rostova",
    title: "Carbon Desk Lead",
    role: "desk_lead",
    roleLabel: "Desk Lead",
    desk: "Voluntary & Compliance Carbon Desk",
    email: "elena.rostova@verdo.local",
    permissions: [
      "ledger:read",
      "approvals:decide",
      "orders:approve",
      "retirements:approve",
      "mrv:verify",
      "audit:read",
    ],
  },
  {
    id: "persona-ops-analyst",
    name: "Marcus Chen",
    title: "Carbon Operations Analyst",
    role: "operations_analyst",
    roleLabel: "Ops Analyst",
    desk: "Settlement & Retirement Operations",
    email: "marcus.chen@verdo.local",
    permissions: [
      "ledger:read",
      "approvals:decide",
      "orders:approve",
      "retirements:approve",
      "audit:read",
    ],
  },
  {
    id: "persona-mrv-verifier",
    name: "Priya Nair",
    title: "MRV Lead Verifier",
    role: "mrv_verifier",
    roleLabel: "MRV Verifier",
    desk: "Measurement & Verification Assurance",
    email: "priya.nair@verdo.local",
    permissions: ["ledger:read", "mrv:verify", "approvals:decide", "audit:read"],
  },
  {
    id: "persona-compliance-auditor",
    name: "David Okafor",
    title: "Compliance Auditor",
    role: "compliance_auditor",
    roleLabel: "Auditor",
    desk: "Internal Carbon Governance",
    email: "david.okafor@verdo.local",
    permissions: ["ledger:read", "audit:read"],
  },
];

const BASELINE_SOURCE_EVIDENCE: readonly SourceEvidence[] = [
  {
    id: "ev-ledger-genesis",
    title: "Verdo Q1 2026 Offline Ledger Baseline Snapshot",
    kind: "audit_memo",
    sourceSystem: "Verdo Internal Governance Pack",
    referenceCode: "VRD-BASE-2026-Q1",
    capturedAt: "2026-03-01T08:00:00Z",
    verifiedBy: "David Okafor",
    summary: "Signed offline baseline opening balances for Q1 2026 synthetic desk verification.",
    checksum: "sha256:9f82a10c4d1e7b30",
  },
  {
    id: "ev-ghg-s1-rotterdam",
    title: "Rotterdam Logistics Fleet Fuel Telemetry Q1 2026",
    kind: "meter_reading",
    sourceSystem: "GHG Protocol Scope 1 Workbook",
    referenceCode: "GHG-S1-RTM-2026Q1",
    capturedAt: "2026-03-10T10:30:00Z",
    verifiedBy: "Priya Nair",
    summary: "Direct diesel and LNG combustion logs reconciled against DEFRA 2026 factors.",
    checksum: "sha256:1c4a98f20e7b5512",
  },
  {
    id: "ev-ghg-s2-frankfurt",
    title: "Frankfurt Data Center Grid Electricity Statements Q1 2026",
    kind: "emission_factor",
    sourceSystem: "IEA Market-Based Grid Ledger",
    referenceCode: "GHG-S2-FRA-2026Q1",
    capturedAt: "2026-03-11T14:15:00Z",
    verifiedBy: "Priya Nair",
    summary: "Utility meter invoices and hourly residual-mix emission factors for Frankfurt DC.",
    checksum: "sha256:4b71d3e92a11c840",
  },
  {
    id: "ev-ghg-s3-supply",
    title: "Upstream Packaging & Sea Freight Activity Ledger Q1 2026",
    kind: "emission_factor",
    sourceSystem: "GHG Protocol Scope 3 Cat 1 & 4 Extract",
    referenceCode: "GHG-S3-SUP-2026Q1",
    capturedAt: "2026-03-12T16:00:00Z",
    verifiedBy: "Elena Rostova",
    summary: "Supplier-specific EPD factors and container tonne-km bills of lading.",
    checksum: "sha256:7d3e20b88f90a415",
  },
  {
    id: "ev-ghg-s3-travel",
    title: "Corporate Aviation & Rail Travel Summary Q4 2025",
    kind: "invoice",
    sourceSystem: "TMC Spend & Distance Reconciliation",
    referenceCode: "GHG-S3-TRV-2025Q4",
    capturedAt: "2026-01-18T11:00:00Z",
    verifiedBy: "David Okafor",
    summary: "Audited Q4 2025 passenger-km logs with cabin-class radiative forcing multipliers.",
    checksum: "sha256:2e95c44a6b18f302",
  },
  {
    id: "ev-reg-biochar-01",
    title: "Puro.earth CORC Issuance Certificate — Nordic Biochar Hub",
    kind: "registry_certificate",
    sourceSystem: "Puro.earth Registry Extract (Synthetic)",
    referenceCode: "PURO-SYN-2025-8810",
    capturedAt: "2026-02-04T09:20:00Z",
    verifiedBy: "Priya Nair",
    summary: "Verified 4,200 tCO2e biochar carbon removal issuance from Nordic forestry residues.",
    checksum: "sha256:8a14b67c3f02e911",
  },
  {
    id: "ev-reg-mangrove-02",
    title: "Verra VCS Blue Carbon Issuance — Sundarbans Delta",
    kind: "registry_certificate",
    sourceSystem: "Verra VCS Registry Extract (Synthetic)",
    referenceCode: "VCS-SYN-4412-2025",
    capturedAt: "2026-02-12T12:45:00Z",
    verifiedBy: "Priya Nair",
    summary: "Verified 6,500 tCO2e VM0033 tidal wetland and mangrove restoration batch.",
    checksum: "sha256:5f29e11d7c40b238",
  },
  {
    id: "ev-reg-dac-03",
    title: "Isometric Permanent Storage Certificate — Reykjanes DAC",
    kind: "registry_certificate",
    sourceSystem: "Isometric Registry Extract (Synthetic)",
    referenceCode: "ISO-SYN-2026-0309",
    capturedAt: "2026-02-26T15:10:00Z",
    verifiedBy: "Elena Rostova",
    summary: "Verified 1,800 tCO2e basalt mineralization direct air capture batch.",
    checksum: "sha256:6c80a53e9d21f764",
  },
  {
    id: "ev-reg-cookstove-04",
    title: "Gold Standard Clean Biomass Issuance — Rift Valley",
    kind: "registry_certificate",
    sourceSystem: "Gold Standard Impact Registry (Synthetic)",
    referenceCode: "GS-SYN-2024-7721",
    capturedAt: "2026-01-29T08:40:00Z",
    verifiedBy: "David Okafor",
    summary: "Verified 3,400 tCO2e metered clean cookstove emission avoidance batch.",
    checksum: "sha256:3a67f82b1e54d099",
  },
  {
    id: "ev-kyc-partners",
    title: "Q1 2026 Counterparty KYB & Sanctions Clearance Pack",
    kind: "audit_memo",
    sourceSystem: "Verdo Compliance Registry",
    referenceCode: "KYB-2026-Q1-ALL",
    capturedAt: "2026-03-02T11:30:00Z",
    verifiedBy: "David Okafor",
    summary: "Counterparty onboarding, beneficial ownership, and credit limit sign-offs.",
    checksum: "sha256:0d44c91f8a73e520",
  },
  {
    id: "ev-ord-101-po",
    title: "Northstar Logistics Binding Offtake PO #NS-4091",
    kind: "invoice",
    sourceSystem: "Verdo B2B Trade Capture",
    referenceCode: "PO-NS-4091",
    capturedAt: "2026-03-14T09:15:00Z",
    verifiedBy: "Marcus Chen",
    summary: "Executed purchase order for 850 tCO2e Nordic Biochar at $148/t.",
    checksum: "sha256:9b12e76a4c38d501",
  },
  {
    id: "ev-ord-102-po",
    title: "Meridian Cloud Binding Offtake PO #MC-7742",
    kind: "invoice",
    sourceSystem: "Verdo B2B Trade Capture",
    referenceCode: "PO-MC-7742",
    capturedAt: "2026-03-16T13:20:00Z",
    verifiedBy: "Marcus Chen",
    summary: "Pending-approval purchase order for 1,200 tCO2e Sundarbans Mangrove at $38/t.",
    checksum: "sha256:7a53c19e2f80b644",
  },
  {
    id: "ev-ord-103-po",
    title: "Northstar Logistics DAC Allocation PO #NS-4118",
    kind: "invoice",
    sourceSystem: "Verdo B2B Trade Capture",
    referenceCode: "PO-NS-4118",
    capturedAt: "2026-03-17T10:05:00Z",
    verifiedBy: "Marcus Chen",
    summary: "Pending-approval high-durability purchase order for 300 tCO2e Reykjanes DAC at $410/t.",
    checksum: "sha256:4e88b21d6a19c733",
  },
  {
    id: "ev-ret-201-receipt",
    title: "Retirement Confirmation Receipt — Northstar FY25 Residual",
    kind: "retirement_receipt",
    sourceSystem: "Puro.earth Retirement Log (Synthetic)",
    referenceCode: "RET-SYN-2026-0201",
    capturedAt: "2026-03-15T17:00:00Z",
    verifiedBy: "Elena Rostova",
    summary: "Serial range retired on behalf of Northstar Logistics for FY25 net-zero claim.",
    checksum: "sha256:2f71d08c5b49a367",
  },
  {
    id: "ev-ret-202-request",
    title: "Retirement Instruction — Meridian Cloud Q1 Compensation",
    kind: "retirement_receipt",
    sourceSystem: "Verdo Retirement Desk Queue",
    referenceCode: "RET-REQ-2026-0202",
    capturedAt: "2026-03-18T11:45:00Z",
    verifiedBy: "Marcus Chen",
    summary: "Beneficiary claim instruction for 450 tCO2e Sundarbans Mangrove retirement.",
    checksum: "sha256:6b39a47e1d82f910",
  },
  {
    id: "ev-mrv-round-01",
    title: "MRV Round 1 Lab Pyrolysis & Biochar Stability Report",
    kind: "mrv_report",
    sourceSystem: "DNV Assurance Portal (Synthetic)",
    referenceCode: "MRV-DNV-2026-01",
    capturedAt: "2026-03-08T15:30:00Z",
    verifiedBy: "Priya Nair",
    summary: "H/Corg molar ratio sampling confirming >100-year permanence with 2.4% uncertainty.",
    checksum: "sha256:1e63f94a8c27b508",
  },
  {
    id: "ev-mrv-round-02",
    title: "MRV Round 2 Sentinel-2 Mangrove Biomass Telemetry",
    kind: "mrv_report",
    sourceSystem: "SGS Earth Observation MRV (Synthetic)",
    referenceCode: "MRV-SGS-2026-02",
    capturedAt: "2026-03-19T08:15:00Z",
    verifiedBy: "Priya Nair",
    summary: "Satellite canopy density and soil organic carbon cores awaiting desk sign-off.",
    checksum: "sha256:8d25c71b4e93a612",
  },
];

const BASELINE_PARTNERS: readonly PartnerAccount[] = [
  {
    id: "prt-northstar",
    name: "Northstar Logistics AG",
    accountType: "enterprise_buyer",
    region: "EU-West",
    kycStatus: "verified",
    creditLimitUsd: 500000,
    contactEmail: "sustainability@northstar.example",
    createdAt: "2025-11-10T09:00:00Z",
    evidenceIds: ["ev-kyc-partners"],
  },
  {
    id: "prt-meridian",
    name: "Meridian Cloud Systems",
    accountType: "enterprise_buyer",
    region: "US-East",
    kycStatus: "verified",
    creditLimitUsd: 350000,
    contactEmail: "climate@meridian.example",
    createdAt: "2025-12-03T14:00:00Z",
    evidenceIds: ["ev-kyc-partners"],
  },
  {
    id: "prt-helios",
    name: "Helios Biochar & DAC Developers",
    accountType: "project_developer",
    region: "Nordics",
    kycStatus: "verified",
    creditLimitUsd: 250000,
    contactEmail: "issuance@helios.example",
    createdAt: "2025-09-19T10:30:00Z",
    evidenceIds: ["ev-kyc-partners", "ev-reg-biochar-01"],
  },
  {
    id: "prt-kestrel",
    name: "Kestrel Coastal Restoration Trust",
    accountType: "project_developer",
    region: "South Asia",
    kycStatus: "verified",
    creditLimitUsd: 200000,
    contactEmail: "registry@kestrel.example",
    createdAt: "2025-10-08T07:45:00Z",
    evidenceIds: ["ev-kyc-partners", "ev-reg-mangrove-02"],
  },
];

const BASELINE_INVENTORIES: readonly EmissionsInventory[] = [
  {
    id: "inv-2026-q1-s1",
    reportingPeriod: "2026-Q1",
    facility: "Rotterdam Logistics Hub",
    region: "EU-West",
    scope: "scope_1",
    category: "Mobile Combustion — Heavy Fleet",
    tonnesCo2e: 1420,
    methodology: "GHG Protocol Corporate Standard (DEFRA 2026)",
    status: "verified",
    updatedAt: "2026-03-10T10:30:00Z",
    evidenceIds: ["ev-ghg-s1-rotterdam"],
  },
  {
    id: "inv-2026-q1-s2",
    reportingPeriod: "2026-Q1",
    facility: "Frankfurt Primary Data Center",
    region: "EU-Central",
    scope: "scope_2",
    category: "Purchased Electricity (Market-Based)",
    tonnesCo2e: 890,
    methodology: "GHG Protocol Scope 2 Guidance",
    status: "verified",
    updatedAt: "2026-03-11T14:15:00Z",
    evidenceIds: ["ev-ghg-s2-frankfurt"],
  },
  {
    id: "inv-2026-q1-s3",
    reportingPeriod: "2026-Q1",
    facility: "Global Maritime & Packaging Supply",
    region: "Global",
    scope: "scope_3",
    category: "Cat 1 & 4 — Purchased Goods & Upstream Freight",
    tonnesCo2e: 3180,
    methodology: "GHG Protocol Scope 3 Hybrid Method",
    status: "in_review",
    updatedAt: "2026-03-12T16:00:00Z",
    evidenceIds: ["ev-ghg-s3-supply"],
  },
  {
    id: "inv-2025-q4-s3",
    reportingPeriod: "2025-Q4",
    facility: "Corporate Headquarters & Regional Offices",
    region: "EU-West",
    scope: "scope_3",
    category: "Cat 6 — Business Travel",
    tonnesCo2e: 410,
    methodology: "DEFRA Passenger-km Distance Factors",
    status: "verified",
    updatedAt: "2026-01-18T11:00:00Z",
    evidenceIds: ["ev-ghg-s3-travel"],
  },
];

const BASELINE_BATCHES: readonly CreditBatch[] = [
  {
    id: "bat-biochar-01",
    projectName: "Nordic Biochar Carbon Removal Hub",
    registry: "Puro.earth",
    methodology: "Puro Biochar Methodology v3",
    vintageYear: 2025,
    region: "Nordics",
    developerPartnerId: "prt-helios",
    totalTonnes: 4200,
    availableTonnes: 3350,
    retiredTonnes: 850,
    unitPriceUsd: 148,
    status: "active",
    issuedAt: "2026-02-04T09:20:00Z",
    evidenceIds: ["ev-reg-biochar-01", "ev-mrv-round-01"],
  },
  {
    id: "bat-mangrove-02",
    projectName: "Sundarbans Delta Blue Carbon Restoration",
    registry: "Verra VCS",
    methodology: "VM0033 Tidal Wetland Restoration",
    vintageYear: 2025,
    region: "South Asia",
    developerPartnerId: "prt-kestrel",
    totalTonnes: 6500,
    availableTonnes: 5900,
    retiredTonnes: 600,
    unitPriceUsd: 38,
    status: "active",
    issuedAt: "2026-02-12T12:45:00Z",
    evidenceIds: ["ev-reg-mangrove-02", "ev-mrv-round-02"],
  },
  {
    id: "bat-dac-03",
    projectName: "Reykjanes Basalt Direct Air Capture",
    registry: "Isometric",
    methodology: "Isometric Direct Air Capture v1.1",
    vintageYear: 2026,
    region: "Iceland",
    developerPartnerId: "prt-helios",
    totalTonnes: 1800,
    availableTonnes: 1800,
    retiredTonnes: 0,
    unitPriceUsd: 410,
    status: "reserved",
    issuedAt: "2026-02-26T15:10:00Z",
    evidenceIds: ["ev-reg-dac-03"],
  },
  {
    id: "bat-cookstove-04",
    projectName: "Rift Valley Metered Clean Cookstoves",
    registry: "Gold Standard",
    methodology: "GS TPDDTEC Metered Methodology",
    vintageYear: 2024,
    region: "East Africa",
    developerPartnerId: "prt-kestrel",
    totalTonnes: 3400,
    availableTonnes: 2600,
    retiredTonnes: 800,
    unitPriceUsd: 24,
    status: "active",
    issuedAt: "2026-01-29T08:40:00Z",
    evidenceIds: ["ev-reg-cookstove-04"],
  },
];

const BASELINE_ORDERS: readonly B2BOrder[] = [
  {
    id: "ord-2026-101",
    orderNumber: "VRD-ORD-101",
    partnerId: "prt-northstar",
    batchId: "bat-biochar-01",
    tonnes: 850,
    unitPriceUsd: 148,
    totalUsd: 125800,
    status: "settled",
    requestedBy: "Marcus Chen",
    createdAt: "2026-03-14T09:15:00Z",
    updatedAt: "2026-03-15T16:40:00Z",
    evidenceIds: ["ev-ord-101-po", "ev-reg-biochar-01"],
  },
  {
    id: "ord-2026-102",
    orderNumber: "VRD-ORD-102",
    partnerId: "prt-meridian",
    batchId: "bat-mangrove-02",
    tonnes: 1200,
    unitPriceUsd: 38,
    totalUsd: 45600,
    status: "pending_approval",
    requestedBy: "Marcus Chen",
    createdAt: "2026-03-16T13:20:00Z",
    updatedAt: "2026-03-16T13:20:00Z",
    evidenceIds: ["ev-ord-102-po", "ev-reg-mangrove-02"],
  },
  {
    id: "ord-2026-103",
    orderNumber: "VRD-ORD-103",
    partnerId: "prt-northstar",
    batchId: "bat-dac-03",
    tonnes: 300,
    unitPriceUsd: 410,
    totalUsd: 123000,
    status: "pending_approval",
    requestedBy: "Marcus Chen",
    createdAt: "2026-03-17T10:05:00Z",
    updatedAt: "2026-03-17T10:05:00Z",
    evidenceIds: ["ev-ord-103-po", "ev-reg-dac-03"],
  },
];

const BASELINE_RETIREMENTS: readonly RetirementRecord[] = [
  {
    id: "ret-2026-201",
    certificateCode: "VRD-RET-2026-0201",
    batchId: "bat-biochar-01",
    partnerId: "prt-northstar",
    orderId: "ord-2026-101",
    beneficiaryName: "Northstar Logistics AG — FY25 Residual Footprint",
    tonnes: 850,
    status: "retired",
    claimPeriod: "FY2025",
    requestedAt: "2026-03-15T12:00:00Z",
    retiredAt: "2026-03-15T17:00:00Z",
    evidenceIds: ["ev-ret-201-receipt", "ev-reg-biochar-01"],
  },
  {
    id: "ret-2026-202",
    certificateCode: "VRD-RET-2026-0202",
    batchId: "bat-mangrove-02",
    partnerId: "prt-meridian",
    orderId: "ord-2026-102",
    beneficiaryName: "Meridian Cloud Systems — Q1 2026 Scope 2 Compensation",
    tonnes: 450,
    status: "pending_approval",
    claimPeriod: "2026-Q1",
    requestedAt: "2026-03-18T11:45:00Z",
    retiredAt: null,
    evidenceIds: ["ev-ret-202-request", "ev-reg-mangrove-02"],
  },
];

const BASELINE_MRV_ROUNDS: readonly MrvRound[] = [
  {
    id: "mrv-2026-01",
    batchId: "bat-biochar-01",
    roundNumber: 1,
    verifierOrg: "DNV Climate Assurance",
    measuredTonnes: 4200,
    uncertaintyPct: 2.4,
    status: "verified",
    monitoringPeriod: "2025-H2",
    submittedAt: "2026-03-08T15:30:00Z",
    evidenceIds: ["ev-mrv-round-01", "ev-reg-biochar-01"],
  },
  {
    id: "mrv-2026-02",
    batchId: "bat-mangrove-02",
    roundNumber: 2,
    verifierOrg: "SGS Earth Observation",
    measuredTonnes: 6500,
    uncertaintyPct: 4.1,
    status: "pending_review",
    monitoringPeriod: "2026-Q1",
    submittedAt: "2026-03-19T08:15:00Z",
    evidenceIds: ["ev-mrv-round-02", "ev-reg-mangrove-02"],
  },
];

const BASELINE_APPROVALS: readonly ApprovalRequest[] = [
  {
    id: "apr-2026-01",
    targetType: "order",
    targetId: "ord-2026-102",
    title: "Approve B2B Order VRD-ORD-102 (Meridian Cloud)",
    summary: "1,200 tCO2e Sundarbans Delta Blue Carbon at $38/t ($45,600) within verified credit limit.",
    impactTonnes: 1200,
    impactUsd: 45600,
    status: "pending",
    requestedBy: "Marcus Chen",
    requestedAt: "2026-03-16T13:25:00Z",
    decidedBy: null,
    decidedAt: null,
    decisionNote: null,
    evidenceIds: ["ev-ord-102-po", "ev-reg-mangrove-02"],
  },
  {
    id: "apr-2026-02",
    targetType: "retirement",
    targetId: "ret-2026-202",
    title: "Approve Retirement VRD-RET-2026-0202 (Meridian Cloud)",
    summary: "Retire 450 tCO2e from Sundarbans Delta batch for Q1 2026 Scope 2 compensation claim.",
    impactTonnes: 450,
    impactUsd: 17100,
    status: "pending",
    requestedBy: "Marcus Chen",
    requestedAt: "2026-03-18T11:50:00Z",
    decidedBy: null,
    decidedAt: null,
    decisionNote: null,
    evidenceIds: ["ev-ret-202-request", "ev-reg-mangrove-02"],
  },
  {
    id: "apr-2026-03",
    targetType: "mrv_round",
    targetId: "mrv-2026-02",
    title: "Verify MRV Round 2 — Sundarbans Blue Carbon",
    summary: "SGS Sentinel-2 canopy & soil carbon telemetry confirming 6,500 tCO2e (±4.1%).",
    impactTonnes: 6500,
    impactUsd: null,
    status: "pending",
    requestedBy: "Priya Nair",
    requestedAt: "2026-03-19T08:20:00Z",
    decidedBy: null,
    decidedAt: null,
    decisionNote: null,
    evidenceIds: ["ev-mrv-round-02", "ev-reg-mangrove-02"],
  },
  {
    id: "apr-2026-04",
    targetType: "order",
    targetId: "ord-2026-103",
    title: "Approve B2B Order VRD-ORD-103 (Northstar Logistics DAC)",
    summary: "300 tCO2e Reykjanes Direct Air Capture at $410/t ($123,000) for permanent removal allocation.",
    impactTonnes: 300,
    impactUsd: 123000,
    status: "pending",
    requestedBy: "Marcus Chen",
    requestedAt: "2026-03-17T10:10:00Z",
    decidedBy: null,
    decidedAt: null,
    decisionNote: null,
    evidenceIds: ["ev-ord-103-po", "ev-reg-dac-03"],
  },
];

const BASELINE_AUDIT_LOG: readonly AuditLogEntry[] = [
  {
    id: "aud-0001",
    sequence: 1,
    timestamp: "2026-03-01T08:00:00Z",
    actorId: "persona-compliance-auditor",
    actorName: "David Okafor",
    actorRole: "Auditor",
    action: "seed_initialized",
    entityType: "ledger",
    entityId: SEED_VERSION,
    previousState: null,
    nextState: "initialized",
    note: "Initialized deterministic Q1 2026 offline synthetic ledger baseline.",
    evidenceIds: ["ev-ledger-genesis"],
  },
  {
    id: "aud-0002",
    sequence: 2,
    timestamp: "2026-03-08T16:00:00Z",
    actorId: "persona-mrv-verifier",
    actorName: "Priya Nair",
    actorRole: "MRV Verifier",
    action: "mrv_verified",
    entityType: "mrv_round",
    entityId: "mrv-2026-01",
    previousState: "pending_review",
    nextState: "verified",
    note: "Verified DNV lab biochar stability report for Nordic Biochar Hub.",
    evidenceIds: ["ev-mrv-round-01"],
  },
  {
    id: "aud-0003",
    sequence: 3,
    timestamp: "2026-03-15T16:40:00Z",
    actorId: "persona-desk-lead",
    actorName: "Elena Rostova",
    actorRole: "Desk Lead",
    action: "order_approved",
    entityType: "order",
    entityId: "ord-2026-101",
    previousState: "pending_approval",
    nextState: "settled",
    note: "Approved and settled Northstar Logistics biochar offtake PO #NS-4091.",
    evidenceIds: ["ev-ord-101-po", "ev-reg-biochar-01"],
  },
  {
    id: "aud-0004",
    sequence: 4,
    timestamp: "2026-03-15T17:00:00Z",
    actorId: "persona-desk-lead",
    actorName: "Elena Rostova",
    actorRole: "Desk Lead",
    action: "retirement_approved",
    entityType: "retirement",
    entityId: "ret-2026-201",
    previousState: "pending_approval",
    nextState: "retired",
    note: "Retired 850 tCO2e on Puro.earth for Northstar Logistics FY25 residual claim.",
    evidenceIds: ["ev-ret-201-receipt", "ev-reg-biochar-01"],
  },
];

function freezeAuditEntry(entry: AuditLogEntry): AuditLogEntry {
  return Object.freeze({
    ...entry,
    evidenceIds: Object.freeze([...entry.evidenceIds]),
  });
}

/**
 * Validates referential integrity across all Verdo ledger collections.
 * Ensures every numeric figure and record resolves to valid source evidence
 * and every foreign-key reference (batch, partner, order, approval target) exists.
 */
export function validateSeedIntegrity(state: VerdoLedgerState): SeedIntegrityReport {
  const errors: string[] = [];
  let checkedReferences = 0;

  const ensureUniqueIds = (label: string, items: readonly { id: string }[]): Set<string> => {
    const ids = new Set<string>();
    for (const item of items) {
      if (!item.id || ids.has(item.id)) {
        errors.push(`Duplicate or empty id "${item.id}" in ${label}`);
      }
      ids.add(item.id);
    }
    return ids;
  };

  const evidenceIds = ensureUniqueIds("sourceEvidence", state.sourceEvidence);
  const partnerIds = ensureUniqueIds("partnerAccounts", state.partnerAccounts);
  const inventoryIds = ensureUniqueIds("emissionsInventories", state.emissionsInventories);
  const batchIds = ensureUniqueIds("creditBatches", state.creditBatches);
  const orderIds = ensureUniqueIds("b2bOrders", state.b2bOrders);
  const retirementIds = ensureUniqueIds("retirements", state.retirements);
  const mrvIds = ensureUniqueIds("mrvRounds", state.mrvRounds);
  ensureUniqueIds("approvals", state.approvals);
  ensureUniqueIds("auditLog", state.auditLog);
  ensureUniqueIds("personas", state.personas);

  const checkEvidenceRefs = (label: string, entityId: string, refs: readonly string[]) => {
    if (!refs || refs.length === 0) {
      errors.push(`${label} "${entityId}" must link to at least one sourceEvidence ID`);
      return;
    }
    for (const ref of refs) {
      checkedReferences += 1;
      if (!evidenceIds.has(ref)) {
        errors.push(`${label} "${entityId}" references missing sourceEvidence "${ref}"`);
      }
    }
  };

  for (const partner of state.partnerAccounts) {
    checkEvidenceRefs("partnerAccount", partner.id, partner.evidenceIds);
  }

  for (const inv of state.emissionsInventories) {
    if (inv.tonnesCo2e < 0) {
      errors.push(`emissionsInventory "${inv.id}" has negative tonnesCo2e`);
    }
    checkEvidenceRefs("emissionsInventory", inv.id, inv.evidenceIds);
  }

  for (const batch of state.creditBatches) {
    checkedReferences += 1;
    if (!partnerIds.has(batch.developerPartnerId)) {
      errors.push(
        `creditBatch "${batch.id}" references missing developerPartnerId "${batch.developerPartnerId}"`,
      );
    }
    if (batch.availableTonnes < 0 || batch.retiredTonnes < 0) {
      errors.push(`creditBatch "${batch.id}" has negative tonne balances`);
    }
    if (batch.availableTonnes + batch.retiredTonnes > batch.totalTonnes) {
      errors.push(
        `creditBatch "${batch.id}" available (${batch.availableTonnes}) + retired (${batch.retiredTonnes}) exceeds total (${batch.totalTonnes})`,
      );
    }
    checkEvidenceRefs("creditBatch", batch.id, batch.evidenceIds);
  }

  for (const order of state.b2bOrders) {
    checkedReferences += 2;
    if (!partnerIds.has(order.partnerId)) {
      errors.push(`b2bOrder "${order.id}" references missing partnerId "${order.partnerId}"`);
    }
    if (!batchIds.has(order.batchId)) {
      errors.push(`b2bOrder "${order.id}" references missing batchId "${order.batchId}"`);
    }
    const expectedTotal = Math.round(order.tonnes * order.unitPriceUsd * 100) / 100;
    if (order.totalUsd !== expectedTotal) {
      errors.push(
        `b2bOrder "${order.id}" totalUsd (${order.totalUsd}) does not equal tonnes * unitPriceUsd (${expectedTotal})`,
      );
    }
    checkEvidenceRefs("b2bOrder", order.id, order.evidenceIds);
  }

  for (const ret of state.retirements) {
    checkedReferences += 2;
    if (!batchIds.has(ret.batchId)) {
      errors.push(`retirement "${ret.id}" references missing batchId "${ret.batchId}"`);
    }
    if (!partnerIds.has(ret.partnerId)) {
      errors.push(`retirement "${ret.id}" references missing partnerId "${ret.partnerId}"`);
    }
    if (ret.orderId !== null) {
      checkedReferences += 1;
      if (!orderIds.has(ret.orderId)) {
        errors.push(`retirement "${ret.id}" references missing orderId "${ret.orderId}"`);
      }
    }
    checkEvidenceRefs("retirement", ret.id, ret.evidenceIds);
  }

  for (const mrv of state.mrvRounds) {
    checkedReferences += 1;
    if (!batchIds.has(mrv.batchId)) {
      errors.push(`mrvRound "${mrv.id}" references missing batchId "${mrv.batchId}"`);
    }
    checkEvidenceRefs("mrvRound", mrv.id, mrv.evidenceIds);
  }

  for (const approval of state.approvals) {
    checkedReferences += 1;
    if (approval.targetType === "order" && !orderIds.has(approval.targetId)) {
      errors.push(`approval "${approval.id}" references missing order "${approval.targetId}"`);
    } else if (approval.targetType === "retirement" && !retirementIds.has(approval.targetId)) {
      errors.push(`approval "${approval.id}" references missing retirement "${approval.targetId}"`);
    } else if (approval.targetType === "mrv_round" && !mrvIds.has(approval.targetId)) {
      errors.push(`approval "${approval.id}" references missing mrvRound "${approval.targetId}"`);
    }
    checkEvidenceRefs("approval", approval.id, approval.evidenceIds);
  }

  let expectedSeq = 1;
  for (const entry of state.auditLog) {
    if (entry.sequence !== expectedSeq) {
      errors.push(
        `auditLog "${entry.id}" sequence ${entry.sequence} breaks monotonic order (expected ${expectedSeq})`,
      );
    }
    expectedSeq += 1;
    if (entry.entityType === "inventory" && !inventoryIds.has(entry.entityId)) {
      errors.push(`auditLog "${entry.id}" references missing inventory "${entry.entityId}"`);
    }
    checkEvidenceRefs("auditLog", entry.id, entry.evidenceIds);
  }

  return {
    valid: errors.length === 0,
    errors,
    evidenceCount: state.sourceEvidence.length,
    checkedReferences,
  };
}

/**
 * Returns a fresh, deep-cloned copy of the deterministic baseline Verdo ledger.
 * Throws immediately if referential integrity checks fail.
 */
export function createSeedLedger(): VerdoLedgerState {
  const state: VerdoLedgerState = {
    seedVersion: SEED_VERSION,
    asOf: SEED_AS_OF,
    personas: LOCAL_DESK_PERSONAS.map((p) => ({ ...p, permissions: [...p.permissions] })),
    sourceEvidence: BASELINE_SOURCE_EVIDENCE.map((e) => ({ ...e })),
    partnerAccounts: BASELINE_PARTNERS.map((p) => ({ ...p, evidenceIds: [...p.evidenceIds] })),
    emissionsInventories: BASELINE_INVENTORIES.map((i) => ({ ...i, evidenceIds: [...i.evidenceIds] })),
    creditBatches: BASELINE_BATCHES.map((b) => ({ ...b, evidenceIds: [...b.evidenceIds] })),
    b2bOrders: BASELINE_ORDERS.map((o) => ({ ...o, evidenceIds: [...o.evidenceIds] })),
    retirements: BASELINE_RETIREMENTS.map((r) => ({ ...r, evidenceIds: [...r.evidenceIds] })),
    mrvRounds: BASELINE_MRV_ROUNDS.map((m) => ({ ...m, evidenceIds: [...m.evidenceIds] })),
    approvals: BASELINE_APPROVALS.map((a) => ({ ...a, evidenceIds: [...a.evidenceIds] })),
    auditLog: BASELINE_AUDIT_LOG.map((entry) => freezeAuditEntry(entry)),
  };

  const report = validateSeedIntegrity(state);
  if (!report.valid) {
    throw new Error(`Verdo seed integrity failed:\n${report.errors.join("\n")}`);
  }
  return state;
}
