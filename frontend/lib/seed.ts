export type VerificationStatus = "verified" | "pending_review" | "flagged" | "draft";
export type BatchStatus = "available" | "allocated" | "low_stock" | "retired" | "on_hold";
export type OrderStatus = "open" | "allocated" | "pending_settlement" | "settled" | "on_hold";
export type RetirementStatus = "pending_approval" | "submitted" | "retired" | "held";
export type MrvStatus = "active" | "field_audit" | "verification_due" | "verified" | "flagged";
export type PartnerType = "buyer" | "developer" | "verifier";
export type PartnerStatus = "active" | "review_due" | "onboarding";
export type ApprovalKind = "retirement" | "order_allocation" | "mrv_signoff" | "inventory_lock";
export type ApprovalStatus = "pending" | "approved" | "held";
export type AuditAction =
  | "approval_approved"
  | "approval_held"
  | "retirement_submitted"
  | "mrv_verified"
  | "batch_allocated"
  | "inventory_locked"
  | "order_created";

export interface EvidenceRecord {
  id: string;
  title: string;
  category: "inventory" | "batch" | "order" | "retirement" | "mrv" | "partner" | "approval" | "audit";
  sourceSystem: string;
  issuer: string;
  methodology: string;
  documentRef: string;
  sha256: string;
  capturedAt: string;
  status: VerificationStatus;
  metricLabel: string;
  metricValue: string;
  excerpt: string;
  sourceRoute: string;
  sourceRouteLabel: string;
  relatedIds: string[];
}

export interface InventoryRecord {
  id: string;
  facility: string;
  region: string;
  scope: "Scope 1" | "Scope 2" | "Scope 3";
  category: string;
  period: string;
  methodology: string;
  tonnesCo2e: number;
  priorTonnesCo2e: number;
  status: VerificationStatus;
  owner: string;
  updatedAt: string;
  evidenceId: string;
}

export interface CreditBatch {
  id: string;
  projectName: string;
  registry: "Verra VCS" | "Gold Standard" | "Puro.earth" | "Isometric";
  methodology: string;
  vintage: number;
  country: string;
  availableTonnes: number;
  allocatedTonnes: number;
  retiredTonnes: number;
  bufferPoolPct: number;
  unitPriceUsd: number;
  status: BatchStatus;
  evidenceId: string;
}

export interface OrderRecord {
  id: string;
  partnerId: string;
  partnerName: string;
  batchId: string;
  registry: CreditBatch["registry"];
  tonnes: number;
  unitPriceUsd: number;
  totalUsd: number;
  deliveryQuarter: string;
  status: OrderStatus;
  deskOwner: string;
  createdAt: string;
  evidenceId: string;
}

export interface RetirementRecord {
  id: string;
  beneficiary: string;
  orderId: string;
  batchId: string;
  registry: CreditBatch["registry"];
  serialRange: string;
  tonnes: number;
  reason: string;
  status: RetirementStatus;
  requestedAt: string;
  certificateRef: string;
  evidenceId: string;
}

export interface MrvRound {
  id: string;
  projectName: string;
  batchId: string;
  cycle: string;
  verifier: string;
  method: string;
  sampledPlots: number;
  confidencePct: number;
  varianceTonnes: number;
  dueDate: string;
  status: MrvStatus;
  evidenceId: string;
}

export interface PartnerAccount {
  id: string;
  name: string;
  type: PartnerType;
  region: string;
  registryAccount: string;
  activeContracts: number;
  contractedTonnes: number;
  kycValidUntil: string;
  status: PartnerStatus;
  deskLead: string;
  evidenceId: string;
}

export interface ApprovalItem {
  id: string;
  kind: ApprovalKind;
  title: string;
  targetId: string;
  counterparty: string;
  requestor: string;
  tonnes: number;
  valueUsd: number;
  riskLevel: "high" | "medium" | "low";
  submittedAt: string;
  dueBy: string;
  status: ApprovalStatus;
  summary: string;
  decisionNote?: string;
  decidedBy?: string;
  decidedAt?: string;
  evidenceId: string;
}

export interface AuditEntry {
  id: string;
  timestamp: string;
  actor: string;
  role: string;
  action: AuditAction;
  targetType: string;
  targetId: string;
  summary: string;
  hash: string;
  evidenceId: string;
}

export const DESK_DATE = "2026-12-26";
export const DESK_OPERATOR = {
  name: "Ananya Deshmukh",
  role: "Carbon Desk Lead",
};

export const SEED_EVIDENCE: EvidenceRecord[] = [
  {
    id: "EV-101",
    title: "Q4 2026 Consolidated Emissions Ledger Rollup",
    category: "inventory",
    sourceSystem: "Verdo Emissions Engine",
    issuer: "DNV Assurance Services",
    methodology: "GHG Protocol Corporate Standard",
    documentRef: "GHG-2026-Q4-ROLLUP-01",
    sha256: "9a4f1c2e8b7d40a3e6f2c1a9d8b7e5f4a2c3d1e0b9a8f7c6d5e4a3b2c1d0e9f1",
    capturedAt: "2026-12-26T06:15:00Z",
    status: "verified",
    metricLabel: "Tracked portfolio emissions",
    metricValue: "48,920 tCO2e",
    excerpt: "Consolidated Scope 1, 2, and 3 facility meter logs reconciled against utility invoices and supplier emission factors with 0.4% materiality threshold.",
    sourceRoute: "/inventories",
    sourceRouteLabel: "Emissions inventories",
    relatedIds: ["INV-2026-01", "INV-2026-02", "INV-2026-03"],
  },
  {
    id: "EV-102",
    title: "Pune Industrial Heat Metering & Fuel Ledger",
    category: "inventory",
    sourceSystem: "Plant SCADA Export",
    issuer: "Verdo Operations",
    methodology: "GHG Protocol Scope 1 Stationary Combustion",
    documentRef: "SCADA-PNQ-2026-Q4",
    sha256: "7b3c9d1e4a5f6082c1d9e8a7b6c5d4e3f2a1b0c9d8e7f6a5b4c3d2e1f0a9b8c2",
    capturedAt: "2026-12-24T14:20:00Z",
    status: "verified",
    metricLabel: "Pune Scope 1 emissions",
    metricValue: "14,820 tCO2e",
    excerpt: "Natural gas and backup diesel flowmeter readings across boilers B1 through B4 verified against calibration certificates dated 2026-10-12.",
    sourceRoute: "/inventories",
    sourceRouteLabel: "Emissions inventories",
    relatedIds: ["INV-2026-01"],
  },
  {
    id: "EV-103",
    title: "Rotterdam Logistics Fleet Telemetry Extract",
    category: "inventory",
    sourceSystem: "Fleet Fuel Registry",
    issuer: "SGS Netherlands",
    methodology: "ISO 14064-1 Mobile Combustion",
    documentRef: "SGS-RTM-2026-441",
    sha256: "5e1a2b3c4d5e6f708192a3b4c5d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4",
    capturedAt: "2026-12-23T11:05:00Z",
    status: "pending_review",
    metricLabel: "Rotterdam Scope 1 fleet",
    metricValue: "9,340 tCO2e",
    excerpt: "Heavy-duty drayage fuel cards reconciled for 62 vehicles; two LNG invoices from week 49 remain under verifier sampling.",
    sourceRoute: "/inventories",
    sourceRouteLabel: "Emissions inventories",
    relatedIds: ["INV-2026-02"],
  },
  {
    id: "EV-104",
    title: "EU & APAC Market-Based Electricity RECs Statement",
    category: "inventory",
    sourceSystem: "AIB / I-REC Registry Export",
    issuer: "AIB Central Registry",
    methodology: "GHG Protocol Scope 2 Market-Based",
    documentRef: "IREC-2026-Q4-882",
    sha256: "3c2d1e0f9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a4b3c2d",
    capturedAt: "2026-12-22T09:40:00Z",
    status: "verified",
    metricLabel: "Market-based Scope 2",
    metricValue: "6,480 tCO2e",
    excerpt: "Guarantees of Origin and I-REC cancellations matched to hourly consumption profiles across Frankfurt, Singapore, and Bengaluru sites.",
    sourceRoute: "/inventories",
    sourceRouteLabel: "Emissions inventories",
    relatedIds: ["INV-2026-03"],
  },
  {
    id: "EV-105",
    title: "Upstream Steel & Packaging Supplier Disclosure Packet",
    category: "inventory",
    sourceSystem: "Supplier CDP Feed",
    issuer: "Verdo Supply Chain Desk",
    methodology: "GHG Protocol Scope 3 Cat 1",
    documentRef: "SUP-S3-2026-119",
    sha256: "8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e0d9c8b7a6f5e4d3c2b1a0f9e8d7c",
    capturedAt: "2026-12-25T16:50:00Z",
    status: "flagged",
    metricLabel: "Purchased goods Scope 3",
    metricValue: "18,280 tCO2e",
    excerpt: "Primary supplier emission factor for cold-rolled steel increased 11.4% over Q3 baseline; flagged for methodology reconciliation before annual lock.",
    sourceRoute: "/inventories",
    sourceRouteLabel: "Emissions inventories",
    relatedIds: ["INV-2026-04"],
  },
  {
    id: "EV-106",
    title: "Verra VCS-2418 Issuance & Buffer Pool Manifest",
    category: "batch",
    sourceSystem: "Verra Registry",
    issuer: "Verra VCS",
    methodology: "VM0047 Afforestation & Reforestation",
    documentRef: "VCS-2418-2025-MAN",
    sha256: "1f2e3d4c5b6a798897a6b5c4d3e2f109182736455463728190a1b2c3d4e5f607",
    capturedAt: "2026-12-20T08:10:00Z",
    status: "verified",
    metricLabel: "VCS-2418 available volume",
    metricValue: "18,400 tCO2e",
    excerpt: "Verified issuance of 24,000 VCUs with 15.0% non-permanence buffer pool locked in Verra pooled buffer account.",
    sourceRoute: "/batches",
    sourceRouteLabel: "Credit batches",
    relatedIds: ["BCH-VCS-2418"],
  },
  {
    id: "EV-107",
    title: "Puro.earth Biochar CORC Serial Manifest",
    category: "batch",
    sourceSystem: "Puro Registry",
    issuer: "Puro.earth",
    methodology: "Puro Biochar Edition 2022 v3",
    documentRef: "PURO-CORC-88412",
    sha256: "2a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f70819",
    capturedAt: "2026-12-21T13:30:00Z",
    status: "verified",
    metricLabel: "Puro Biochar available",
    metricValue: "4,650 tCO2e",
    excerpt: "Lab H/Corg ratio measured at 0.34 across 19 kiln production lots; permanence rating exceeds 100-year threshold.",
    sourceRoute: "/batches",
    sourceRouteLabel: "Credit batches",
    relatedIds: ["BCH-PURO-884"],
  },
  {
    id: "EV-108",
    title: "Gold Standard GS-11902 Clean Cookstoves Verification",
    category: "batch",
    sourceSystem: "Gold Standard Impact Registry",
    issuer: "Gold Standard",
    methodology: "TPDDTEC v4.0 Metered Thermal",
    documentRef: "GS-11902-V2025",
    sha256: "4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c",
    capturedAt: "2026-12-19T10:15:00Z",
    status: "verified",
    metricLabel: "GS-11902 available volume",
    metricValue: "9,120 tCO2e",
    excerpt: "Usage sensor telemetry across 14,200 households in Kenya confirmed 78.4% daily adoption with zero double-counting claims.",
    sourceRoute: "/batches",
    sourceRouteLabel: "Credit batches",
    relatedIds: ["BCH-GS-11902"],
  },
  {
    id: "EV-109",
    title: "Isometric Enhanced Rock Weathering Batch Dossier",
    category: "batch",
    sourceSystem: "Isometric Certify",
    issuer: "Isometric",
    methodology: "Isometric ERW Protocol v1.1",
    documentRef: "ISO-ERW-2026-09",
    sha256: "6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e",
    capturedAt: "2026-12-25T15:00:00Z",
    status: "pending_review",
    metricLabel: "ERW-2026-09 available",
    metricValue: "2,150 tCO2e",
    excerpt: "Pore-water alkalinity and basalt feedstock grain-size analysis uploaded; awaiting final third-party geochemical sign-off.",
    sourceRoute: "/batches",
    sourceRouteLabel: "Credit batches",
    relatedIds: ["BCH-ISO-009"],
  },
  {
    id: "EV-110",
    title: "Verra VCS-1894 Mangrove Blue Carbon Hold Notice",
    category: "batch",
    sourceSystem: "Verra Registry",
    issuer: "Verra VCS",
    methodology: "VM0033 Tidal Wetland Restoration",
    documentRef: "VCS-1894-HOLD-02",
    sha256: "91a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f80",
    capturedAt: "2026-12-24T17:45:00Z",
    status: "flagged",
    metricLabel: "VCS-1894 on-hold volume",
    metricValue: "5,200 tCO2e",
    excerpt: "Batch placed on desk hold pending Sentinel-2 canopy variance review in MRV Round MRV-2026-04.",
    sourceRoute: "/batches",
    sourceRouteLabel: "Credit batches",
    relatedIds: ["BCH-VCS-1894", "MRV-2026-04"],
  },
  {
    id: "EV-111",
    title: "Nordic Rail Freight B2B Offtake Confirmation ORD-4091",
    category: "order",
    sourceSystem: "Verdo Trade Capture",
    issuer: "Nordic Rail Freight AB",
    methodology: "ISDA Verified Carbon Credit Confirmation",
    documentRef: "ORD-4091-SIGNED",
    sha256: "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90",
    capturedAt: "2026-12-23T12:00:00Z",
    status: "verified",
    metricLabel: "ORD-4091 contracted value",
    metricValue: "$442,000 (2,600 tCO2e)",
    excerpt: "Firm delivery order for 2,600 tonnes Puro Biochar CORCs at $170/t for Q1 2027 retirement under Nordic Rail SBTi net-zero claim.",
    sourceRoute: "/orders",
    sourceRouteLabel: "B2B orders",
    relatedIds: ["ORD-4091"],
  },
  {
    id: "EV-112",
    title: "Helios Semiconductor Allocation Term Sheet ORD-4092",
    category: "order",
    sourceSystem: "Verdo Trade Capture",
    issuer: "Helios Semiconductor GmbH",
    methodology: "Master Carbon Purchase Agreement",
    documentRef: "ORD-4092-ALLOC",
    sha256: "b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1",
    capturedAt: "2026-12-24T09:30:00Z",
    status: "pending_review",
    metricLabel: "ORD-4092 contracted value",
    metricValue: "$224,000 (6,400 tCO2e)",
    excerpt: "Allocation request for 6,400 tonnes VCS-2418 afforestation credits at $35/t; exceeds desk auto-allocation limit of 5,000 tCO2e.",
    sourceRoute: "/orders",
    sourceRouteLabel: "B2B orders",
    relatedIds: ["ORD-4092", "APR-902"],
  },
  {
    id: "EV-113",
    title: "Meridian Maritime Settlement Receipt ORD-4088",
    category: "order",
    sourceSystem: "Treasury Settlement Ledger",
    issuer: "Meridian Maritime Pte Ltd",
    methodology: "Delivery-vs-Payment Registry Transfer",
    documentRef: "SETTLE-4088-WIRE",
    sha256: "c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2",
    capturedAt: "2026-12-18T16:10:00Z",
    status: "verified",
    metricLabel: "ORD-4088 settled volume",
    metricValue: "$136,800 (4,800 tCO2e)",
    excerpt: "Wire settlement cleared; 4,800 Gold Standard credits moved to retirement queue for FY2026 maritime emissions offset.",
    sourceRoute: "/orders",
    sourceRouteLabel: "B2B orders",
    relatedIds: ["ORD-4088"],
  },
  {
    id: "EV-114",
    title: "Solstice Cloud Infrastructure Order ORD-4095",
    category: "order",
    sourceSystem: "Verdo Trade Capture",
    issuer: "Solstice Cloud Inc",
    methodology: "ISDA Verified Carbon Credit Confirmation",
    documentRef: "ORD-4095-OPEN",
    sha256: "d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3",
    capturedAt: "2026-12-25T18:20:00Z",
    status: "pending_review",
    metricLabel: "ORD-4095 open volume",
    metricValue: "$360,000 (1,200 tCO2e)",
    excerpt: "Open order for 1,200 tonnes Isometric ERW removals at $300/t pending batch BCH-ISO-009 final verification.",
    sourceRoute: "/orders",
    sourceRouteLabel: "B2B orders",
    relatedIds: ["ORD-4095"],
  },
  {
    id: "EV-115",
    title: "Retirement Instruction RET-7104 (Nordic Rail Q4)",
    category: "retirement",
    sourceSystem: "Puro Registry Queue",
    issuer: "Verdo Desk Operations",
    methodology: "Puro CORC Beneficiary Retirement",
    documentRef: "RET-7104-INSTR",
    sha256: "e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4",
    capturedAt: "2026-12-26T07:10:00Z",
    status: "pending_review",
    metricLabel: "RET-7104 pending retirement",
    metricValue: "1,400 tCO2e",
    excerpt: "Beneficiary retirement instruction for Nordic Rail Freight AB covering serial block PURO-2025-884-0001 to 1400; requires Carbon Desk Lead sign-off.",
    sourceRoute: "/retirements",
    sourceRouteLabel: "Retirements",
    relatedIds: ["RET-7104", "APR-901"],
  },
  {
    id: "EV-116",
    title: "Gold Standard Retirement Certificate RET-7098",
    category: "retirement",
    sourceSystem: "Gold Standard Impact Registry",
    issuer: "Gold Standard",
    methodology: "GS Permanent Cancellation Attestation",
    documentRef: "GS-CERT-2026-7098",
    sha256: "f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5",
    capturedAt: "2026-12-19T14:40:00Z",
    status: "verified",
    metricLabel: "RET-7098 retired volume",
    metricValue: "4,800 tCO2e",
    excerpt: "Permanent cancellation confirmed on Gold Standard registry for Meridian Maritime Pte Ltd FY2026 compliance claim.",
    sourceRoute: "/retirements",
    sourceRouteLabel: "Retirements",
    relatedIds: ["RET-7098"],
  },
  {
    id: "EV-117",
    title: "Verra Retirement Submission RET-7101",
    category: "retirement",
    sourceSystem: "Verra Registry",
    issuer: "Verra VCS",
    methodology: "VCS Serial Retirement Receipt",
    documentRef: "VCS-RET-2026-7101",
    sha256: "0718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f6",
    capturedAt: "2026-12-22T15:55:00Z",
    status: "verified",
    metricLabel: "RET-7101 submitted volume",
    metricValue: "3,200 tCO2e",
    excerpt: "Retirement batch submitted to Verra registry for Kestrel Logistics AG; serials locked and awaiting PDF certificate issuance.",
    sourceRoute: "/retirements",
    sourceRouteLabel: "Retirements",
    relatedIds: ["RET-7101"],
  },
  {
    id: "EV-118",
    title: "MRV Round 01 LiDAR Biomass Survey (VCS-2418)",
    category: "mrv",
    sourceSystem: "Verdo Remote Sensing",
    issuer: "SCS Global Services",
    methodology: "Airborne LiDAR + 48 Ground Plots",
    documentRef: "MRV-2026-01-LIDAR",
    sha256: "18293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f607",
    capturedAt: "2026-12-15T10:00:00Z",
    status: "verified",
    metricLabel: "MRV-2026-01 confidence",
    metricValue: "96.4% (48 plots)",
    excerpt: "Above-ground biomass density reconciled within +1.2% of modeled growth curve across 48 stratified sample plots.",
    sourceRoute: "/mrv",
    sourceRouteLabel: "MRV rounds",
    relatedIds: ["MRV-2026-01"],
  },
  {
    id: "EV-119",
    title: "MRV Round 02 Biochar Pyrolysis Batch Audit",
    category: "mrv",
    sourceSystem: "Kiln Telemetry & Lab LIMS",
    issuer: "DNV Assurance Services",
    methodology: "Direct Mass Balance + Elemental Analysis",
    documentRef: "MRV-2026-02-LAB",
    sha256: "293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718",
    capturedAt: "2026-12-23T08:45:00Z",
    status: "pending_review",
    metricLabel: "MRV-2026-02 confidence",
    metricValue: "98.1% (19 lots)",
    excerpt: "Continuous thermocouple logs and moisture-corrected feedstock weights passed automated checks; awaiting desk sign-off.",
    sourceRoute: "/mrv",
    sourceRouteLabel: "MRV rounds",
    relatedIds: ["MRV-2026-02", "APR-903"],
  },
  {
    id: "EV-120",
    title: "MRV Round 04 Mangrove Canopy Anomaly Report",
    category: "mrv",
    sourceSystem: "Sentinel-2 SAR Pipeline",
    issuer: "TUV SUD Climate",
    methodology: "SAR Canopy Cover + Soil Core Sampling",
    documentRef: "MRV-2026-04-ANOM",
    sha256: "3a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f6071829",
    capturedAt: "2026-12-24T17:30:00Z",
    status: "flagged",
    metricLabel: "MRV-2026-04 variance",
    metricValue: "-640 tCO2e (84.2%)",
    excerpt: "Cyclone tidal surge impacted 3 coastal transects in parcel C; field audit scheduled before releasing batch BCH-VCS-1894.",
    sourceRoute: "/mrv",
    sourceRouteLabel: "MRV rounds",
    relatedIds: ["MRV-2026-04", "BCH-VCS-1894"],
  },
  {
    id: "EV-121",
    title: "Partner Registry & KYC Verification Dossier",
    category: "partner",
    sourceSystem: "Verdo Counterparty Registry",
    issuer: "Compliance Operations",
    methodology: "Registry Account & Sanctions Attestation",
    documentRef: "KYC-2026-PORTFOLIO",
    sha256: "4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a",
    capturedAt: "2026-12-20T11:20:00Z",
    status: "verified",
    metricLabel: "Verified counterparties",
    metricValue: "6 partners (21,400 tCO2e)",
    excerpt: "Registry sub-account ownership, beneficial ownership declarations, and annual sanctions screening confirmed for active desk counterparties.",
    sourceRoute: "/partners",
    sourceRouteLabel: "Partner accounts",
    relatedIds: ["PRT-001", "PRT-002", "PRT-003", "PRT-004", "PRT-005", "PRT-006"],
  },
  {
    id: "EV-122",
    title: "Daily Carbon Desk Summary Snapshot",
    category: "audit",
    sourceSystem: "Verdo Ledger Engine",
    issuer: "Verdo Carbon Desk",
    methodology: "Deterministic Ledger Reconciliation",
    documentRef: "DESK-SNAP-2026-12-26",
    sha256: "5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b",
    capturedAt: "2026-12-26T08:00:00Z",
    status: "verified",
    metricLabel: "Available verified credits",
    metricValue: "34,320 tCO2e",
    excerpt: "Opening balance check across Verra, Gold Standard, Puro.earth, and Isometric sub-accounts; zero unreconciled serials.",
    sourceRoute: "/audit",
    sourceRouteLabel: "Audit log",
    relatedIds: ["AUD-501", "AUD-502"],
  },
];

export const SEED_INVENTORIES: InventoryRecord[] = [
  {
    id: "INV-2026-01",
    facility: "Pune Industrial Plant",
    region: "India",
    scope: "Scope 1",
    category: "Stationary Combustion",
    period: "2026-Q4",
    methodology: "GHG Protocol Direct Metering",
    tonnesCo2e: 14820,
    priorTonnesCo2e: 15410,
    status: "verified",
    owner: "R. Kulkarni",
    updatedAt: "2026-12-24",
    evidenceId: "EV-102",
  },
  {
    id: "INV-2026-02",
    facility: "Rotterdam Logistics Hub",
    region: "Netherlands",
    scope: "Scope 1",
    category: "Mobile Fleet Combustion",
    period: "2026-Q4",
    methodology: "ISO 14064-1 Fuel Ledger",
    tonnesCo2e: 9340,
    priorTonnesCo2e: 9120,
    status: "pending_review",
    owner: "M. van Dijk",
    updatedAt: "2026-12-23",
    evidenceId: "EV-103",
  },
  {
    id: "INV-2026-03",
    facility: "EU & APAC Data Centers",
    region: "Multi-region",
    scope: "Scope 2",
    category: "Purchased Electricity (Market)",
    period: "2026-Q4",
    methodology: "GHG Protocol Market-Based",
    tonnesCo2e: 6480,
    priorTonnesCo2e: 7290,
    status: "verified",
    owner: "S. Lindqvist",
    updatedAt: "2026-12-22",
    evidenceId: "EV-104",
  },
  {
    id: "INV-2026-04",
    facility: "Global Upstream Supply Chain",
    region: "Global",
    scope: "Scope 3",
    category: "Cat 1 Purchased Goods",
    period: "2026-Q4",
    methodology: "Hybrid Supplier-Specific",
    tonnesCo2e: 18280,
    priorTonnesCo2e: 16410,
    status: "flagged",
    owner: "K. Tanaka",
    updatedAt: "2026-12-25",
    evidenceId: "EV-105",
  },
];

export const SEED_BATCHES: CreditBatch[] = [
  {
    id: "BCH-VCS-2418",
    projectName: "Cerrado Native Reforestation Corridor",
    registry: "Verra VCS",
    methodology: "VM0047 Afforestation",
    vintage: 2025,
    country: "Brazil",
    availableTonnes: 18400,
    allocatedTonnes: 6400,
    retiredTonnes: 3200,
    bufferPoolPct: 15.0,
    unitPriceUsd: 35,
    status: "available",
    evidenceId: "EV-106",
  },
  {
    id: "BCH-PURO-884",
    projectName: "Nordic Timber Biochar Facility 02",
    registry: "Puro.earth",
    methodology: "Puro Biochar v3",
    vintage: 2025,
    country: "Finland",
    availableTonnes: 4650,
    allocatedTonnes: 2600,
    retiredTonnes: 1400,
    bufferPoolPct: 5.0,
    unitPriceUsd: 170,
    status: "available",
    evidenceId: "EV-107",
  },
  {
    id: "BCH-GS-11902",
    projectName: "Rift Valley Metered Clean Cookstoves",
    registry: "Gold Standard",
    methodology: "TPDDTEC v4.0",
    vintage: 2025,
    country: "Kenya",
    availableTonnes: 9120,
    allocatedTonnes: 1800,
    retiredTonnes: 4800,
    bufferPoolPct: 10.0,
    unitPriceUsd: 28.5,
    status: "available",
    evidenceId: "EV-108",
  },
  {
    id: "BCH-ISO-009",
    projectName: "Deccan Basalt Enhanced Weathering",
    registry: "Isometric",
    methodology: "Isometric ERW v1.1",
    vintage: 2026,
    country: "India",
    availableTonnes: 2150,
    allocatedTonnes: 1200,
    retiredTonnes: 0,
    bufferPoolPct: 8.0,
    unitPriceUsd: 300,
    status: "low_stock",
    evidenceId: "EV-109",
  },
  {
    id: "BCH-VCS-1894",
    projectName: "Sundarbans Tidal Mangrove Restoration",
    registry: "Verra VCS",
    methodology: "VM0033 Blue Carbon",
    vintage: 2024,
    country: "Bangladesh",
    availableTonnes: 5200,
    allocatedTonnes: 0,
    retiredTonnes: 1100,
    bufferPoolPct: 18.0,
    unitPriceUsd: 42,
    status: "on_hold",
    evidenceId: "EV-110",
  },
];

export const SEED_ORDERS: OrderRecord[] = [
  {
    id: "ORD-4091",
    partnerId: "PRT-001",
    partnerName: "Nordic Rail Freight AB",
    batchId: "BCH-PURO-884",
    registry: "Puro.earth",
    tonnes: 2600,
    unitPriceUsd: 170,
    totalUsd: 442000,
    deliveryQuarter: "2027-Q1",
    status: "allocated",
    deskOwner: "A. Deshmukh",
    createdAt: "2026-12-23",
    evidenceId: "EV-111",
  },
  {
    id: "ORD-4092",
    partnerId: "PRT-002",
    partnerName: "Helios Semiconductor GmbH",
    batchId: "BCH-VCS-2418",
    registry: "Verra VCS",
    tonnes: 6400,
    unitPriceUsd: 35,
    totalUsd: 224000,
    deliveryQuarter: "2027-Q1",
    status: "pending_settlement",
    deskOwner: "D. Okafor",
    createdAt: "2026-12-24",
    evidenceId: "EV-112",
  },
  {
    id: "ORD-4088",
    partnerId: "PRT-003",
    partnerName: "Meridian Maritime Pte Ltd",
    batchId: "BCH-GS-11902",
    registry: "Gold Standard",
    tonnes: 4800,
    unitPriceUsd: 28.5,
    totalUsd: 136800,
    deliveryQuarter: "2026-Q4",
    status: "settled",
    deskOwner: "A. Deshmukh",
    createdAt: "2026-12-18",
    evidenceId: "EV-113",
  },
  {
    id: "ORD-4095",
    partnerId: "PRT-004",
    partnerName: "Solstice Cloud Inc",
    batchId: "BCH-ISO-009",
    registry: "Isometric",
    tonnes: 1200,
    unitPriceUsd: 300,
    totalUsd: 360000,
    deliveryQuarter: "2027-Q2",
    status: "open",
    deskOwner: "L. Chen",
    createdAt: "2026-12-25",
    evidenceId: "EV-114",
  },
];

export const SEED_RETIREMENTS: RetirementRecord[] = [
  {
    id: "RET-7104",
    beneficiary: "Nordic Rail Freight AB",
    orderId: "ORD-4091",
    batchId: "BCH-PURO-884",
    registry: "Puro.earth",
    serialRange: "PURO-2025-884-0001..1400",
    tonnes: 1400,
    reason: "FY2026 Scope 1 rail traction residual neutralization",
    status: "pending_approval",
    requestedAt: "2026-12-26",
    certificateRef: "Pending sign-off",
    evidenceId: "EV-115",
  },
  {
    id: "RET-7098",
    beneficiary: "Meridian Maritime Pte Ltd",
    orderId: "ORD-4088",
    batchId: "BCH-GS-11902",
    registry: "Gold Standard",
    serialRange: "GS-11902-2025-4401..9200",
    tonnes: 4800,
    reason: "FY2026 vessel corridor voluntary compensation",
    status: "retired",
    requestedAt: "2026-12-19",
    certificateRef: "GS-CERT-2026-7098",
    evidenceId: "EV-116",
  },
  {
    id: "RET-7101",
    beneficiary: "Kestrel Logistics AG",
    orderId: "ORD-4082",
    batchId: "BCH-VCS-2418",
    registry: "Verra VCS",
    serialRange: "VCS-2418-2025-0001..3200",
    tonnes: 3200,
    reason: "Q4 European freight corridor retirement",
    status: "submitted",
    requestedAt: "2026-12-22",
    certificateRef: "VCS-RET-2026-7101",
    evidenceId: "EV-117",
  },
];

export const SEED_MRV_ROUNDS: MrvRound[] = [
  {
    id: "MRV-2026-01",
    projectName: "Cerrado Native Reforestation Corridor",
    batchId: "BCH-VCS-2418",
    cycle: "2026 Annual",
    verifier: "SCS Global Services",
    method: "Airborne LiDAR + Ground Plots",
    sampledPlots: 48,
    confidencePct: 96.4,
    varianceTonnes: 210,
    dueDate: "2026-12-15",
    status: "verified",
    evidenceId: "EV-118",
  },
  {
    id: "MRV-2026-02",
    projectName: "Nordic Timber Biochar Facility 02",
    batchId: "BCH-PURO-884",
    cycle: "2026 Q4 Lot Audit",
    verifier: "DNV Assurance Services",
    method: "Mass Balance + H/Corg Lab",
    sampledPlots: 19,
    confidencePct: 98.1,
    varianceTonnes: 35,
    dueDate: "2026-12-28",
    status: "verification_due",
    evidenceId: "EV-119",
  },
  {
    id: "MRV-2026-03",
    projectName: "Deccan Basalt Enhanced Weathering",
    batchId: "BCH-ISO-009",
    cycle: "2026 Monsoon Cycle",
    verifier: "Isometric Science Team",
    method: "Pore-Water Alkalinity + Soil Cores",
    sampledPlots: 32,
    confidencePct: 92.8,
    varianceTonnes: -45,
    dueDate: "2027-01-08",
    status: "active",
    evidenceId: "EV-109",
  },
  {
    id: "MRV-2026-04",
    projectName: "Sundarbans Tidal Mangrove Restoration",
    batchId: "BCH-VCS-1894",
    cycle: "2026 Post-Monsoon",
    verifier: "TUV SUD Climate",
    method: "Sentinel-2 SAR + Transect Cores",
    sampledPlots: 24,
    confidencePct: 84.2,
    varianceTonnes: -640,
    dueDate: "2026-12-30",
    status: "flagged",
    evidenceId: "EV-120",
  },
];

export const SEED_PARTNERS: PartnerAccount[] = [
  {
    id: "PRT-001",
    name: "Nordic Rail Freight AB",
    type: "buyer",
    region: "Sweden",
    registryAccount: "PURO-SE-4410",
    activeContracts: 2,
    contractedTonnes: 4000,
    kycValidUntil: "2027-09-30",
    status: "active",
    deskLead: "A. Deshmukh",
    evidenceId: "EV-121",
  },
  {
    id: "PRT-002",
    name: "Helios Semiconductor GmbH",
    type: "buyer",
    region: "Germany",
    registryAccount: "VCS-DE-9012",
    activeContracts: 1,
    contractedTonnes: 6400,
    kycValidUntil: "2027-06-15",
    status: "active",
    deskLead: "D. Okafor",
    evidenceId: "EV-121",
  },
  {
    id: "PRT-003",
    name: "Meridian Maritime Pte Ltd",
    type: "buyer",
    region: "Singapore",
    registryAccount: "GS-SG-3318",
    activeContracts: 2,
    contractedTonnes: 4800,
    kycValidUntil: "2027-04-01",
    status: "active",
    deskLead: "A. Deshmukh",
    evidenceId: "EV-121",
  },
  {
    id: "PRT-004",
    name: "Solstice Cloud Inc",
    type: "buyer",
    region: "United States",
    registryAccount: "ISO-US-1182",
    activeContracts: 1,
    contractedTonnes: 1200,
    kycValidUntil: "2027-01-20",
    status: "review_due",
    deskLead: "L. Chen",
    evidenceId: "EV-121",
  },
  {
    id: "PRT-005",
    name: "Cerrado Restoration Collective",
    type: "developer",
    region: "Brazil",
    registryAccount: "VCS-BR-2418",
    activeContracts: 3,
    contractedTonnes: 28000,
    kycValidUntil: "2027-11-30",
    status: "active",
    deskLead: "D. Okafor",
    evidenceId: "EV-106",
  },
  {
    id: "PRT-006",
    name: "DNV Assurance Services",
    type: "verifier",
    region: "Norway",
    registryAccount: "VVB-ISO14065-09",
    activeContracts: 4,
    contractedTonnes: 0,
    kycValidUntil: "2028-01-01",
    status: "active",
    deskLead: "A. Deshmukh",
    evidenceId: "EV-119",
  },
];

export const SEED_APPROVALS: ApprovalItem[] = [
  {
    id: "APR-901",
    kind: "retirement",
    title: "Approve retirement RET-7104 for Nordic Rail Freight AB",
    targetId: "RET-7104",
    counterparty: "Nordic Rail Freight AB",
    requestor: "L. Chen",
    tonnes: 1400,
    valueUsd: 238000,
    riskLevel: "high",
    submittedAt: "2026-12-26 07:12 UTC",
    dueBy: "2026-12-26 16:00 UTC",
    status: "pending",
    summary: "Permanent registry cancellation of 1,400 Puro Biochar CORCs (PURO-2025-884-0001..1400). Serial custody and beneficiary letter verified.",
    evidenceId: "EV-115",
  },
  {
    id: "APR-902",
    kind: "order_allocation",
    title: "Approve high-volume allocation ORD-4092 (Helios Semiconductor)",
    targetId: "ORD-4092",
    counterparty: "Helios Semiconductor GmbH",
    requestor: "D. Okafor",
    tonnes: 6400,
    valueUsd: 224000,
    riskLevel: "medium",
    submittedAt: "2026-12-24 09:45 UTC",
    dueBy: "2026-12-27 12:00 UTC",
    status: "pending",
    summary: "Exceeds 5,000 tCO2e single-batch allocation threshold on BCH-VCS-2418. Buffer pool remains at 15.0%.",
    evidenceId: "EV-112",
  },
  {
    id: "APR-903",
    kind: "mrv_signoff",
    title: "Sign off MRV Round MRV-2026-02 (Biochar Q4 lots)",
    targetId: "MRV-2026-02",
    counterparty: "DNV Assurance Services",
    requestor: "R. Kulkarni",
    tonnes: 4650,
    valueUsd: 790500,
    riskLevel: "low",
    submittedAt: "2026-12-23 11:20 UTC",
    dueBy: "2026-12-28 18:00 UTC",
    status: "pending",
    summary: "19 pyrolysis lots audited with 98.1% confidence and +35 tCO2e conservative variance.",
    evidenceId: "EV-119",
  },
  {
    id: "APR-899",
    kind: "retirement",
    title: "Approve retirement RET-7098 for Meridian Maritime Pte Ltd",
    targetId: "RET-7098",
    counterparty: "Meridian Maritime Pte Ltd",
    requestor: "D. Okafor",
    tonnes: 4800,
    valueUsd: 136800,
    riskLevel: "medium",
    submittedAt: "2026-12-19 10:15 UTC",
    dueBy: "2026-12-19 17:00 UTC",
    status: "approved",
    summary: "Completed Gold Standard retirement for FY2026 maritime offset claim.",
    decisionNote: "Wire settlement verified and beneficiary account matched.",
    decidedBy: "Ananya Deshmukh",
    decidedAt: "2026-12-19 14:32 UTC",
    evidenceId: "EV-116",
  },
];

export const SEED_AUDIT_LOG: AuditEntry[] = [
  {
    id: "AUD-505",
    timestamp: "2026-12-26 07:12 UTC",
    actor: "L. Chen",
    role: "Desk Operations",
    action: "retirement_submitted",
    targetType: "Retirement",
    targetId: "RET-7104",
    summary: "Queued retirement instruction RET-7104 (1,400 tCO2e Puro Biochar) for desk lead approval.",
    hash: "sha256:e5f60718..c3d4",
    evidenceId: "EV-115",
  },
  {
    id: "AUD-504",
    timestamp: "2026-12-25 18:22 UTC",
    actor: "L. Chen",
    role: "Desk Operations",
    action: "order_created",
    targetType: "B2B Order",
    targetId: "ORD-4095",
    summary: "Captured open order ORD-4095 for Solstice Cloud Inc (1,200 tCO2e Isometric ERW).",
    hash: "sha256:d4e5f607..b2c3",
    evidenceId: "EV-114",
  },
  {
    id: "AUD-503",
    timestamp: "2026-12-24 17:48 UTC",
    actor: "Ananya Deshmukh",
    role: "Carbon Desk Lead",
    action: "approval_held",
    targetType: "Credit Batch",
    targetId: "BCH-VCS-1894",
    summary: "Placed batch BCH-VCS-1894 on hold after Sentinel-2 canopy anomaly (-640 tCO2e) in MRV-2026-04.",
    hash: "sha256:91a2b3c4..7f80",
    evidenceId: "EV-110",
  },
  {
    id: "AUD-502",
    timestamp: "2026-12-23 12:04 UTC",
    actor: "Ananya Deshmukh",
    role: "Carbon Desk Lead",
    action: "batch_allocated",
    targetType: "B2B Order",
    targetId: "ORD-4091",
    summary: "Allocated 2,600 tCO2e from BCH-PURO-884 to Nordic Rail Freight AB.",
    hash: "sha256:a1b2c3d4..8f90",
    evidenceId: "EV-111",
  },
  {
    id: "AUD-501",
    timestamp: "2026-12-19 14:32 UTC",
    actor: "Ananya Deshmukh",
    role: "Carbon Desk Lead",
    action: "approval_approved",
    targetType: "Retirement",
    targetId: "RET-7098",
    summary: "Approved permanent Gold Standard retirement RET-7098 (4,800 tCO2e) for Meridian Maritime Pte Ltd.",
    hash: "sha256:f6071829..d4e5",
    evidenceId: "EV-116",
  },
];
