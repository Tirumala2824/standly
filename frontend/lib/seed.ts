export type EvidenceDomain = "emissions" | "credit_batch" | "order" | "retirement" | "mrv_round";

export type EvidenceDocument = {
  id: string;
  title: string;
  kind: string;
  reference: string;
  recordedAt: string;
};

export type EvidenceRecord = {
  id: string;
  domain: EvidenceDomain;
  entityId: string;
  title: string;
  metricLabel: string;
  metricValue: string;
  calculationBasis: string;
  methodology: string;
  verifiedBy: string;
  recordedAt: string;
  documents: EvidenceDocument[];
  relatedEvidenceIds: string[];
};

export type KpiMetric = {
  id: string;
  label: string;
  value: string;
  unit: string;
  note: string;
  domain: EvidenceDomain;
  evidenceId: string;
  tone?: "default" | "pos" | "warn" | "neg";
};

export type RegistryStandard = "Verra VCS" | "Gold Standard" | "Puro.earth";

export type CreditBatchStatus = "available" | "allocated" | "retired" | "under_mrv";

export type CreditBatch = {
  id: string;
  projectName: string;
  registry: RegistryStandard;
  vintage: string;
  region: string;
  methodology: string;
  availableTco2e: number;
  unitPriceUsd: number;
  status: CreditBatchStatus;
  serialRange: string;
  evidenceId: string;
};

export type ApprovalStatus = "proposed" | "approved" | "rejected";

export type LedgerEntityType = EvidenceDomain | "action";

export type LedgerApproval = {
  id: string;
  kind: "retirement_request" | "batch_allocation" | "mrv_signoff" | "emissions_adjustment";
  title: string;
  counterparty: string;
  entityId: string;
  entityType: LedgerEntityType;
  amountTco2e?: number;
  description: string;
  executes: string;
  status: ApprovalStatus;
  requestedBy: string;
  requestedAt: string;
  decidedBy?: string;
  decidedAt?: string;
  evidenceIds: string[];
};

export type AuditLogEntry = {
  readonly id: string;
  readonly actor: string;
  readonly timestamp: string;
  readonly entityId: string;
  readonly entityType: LedgerEntityType;
  readonly action: "approve" | "reject";
  readonly beforeStatus: string;
  readonly afterStatus: string;
  readonly evidenceIds: readonly string[];
  readonly summary: string;
};

export type SyntheticLedgerState = {
  version: number;
  kpis: KpiMetric[];
  batches: CreditBatch[];
  approvals: LedgerApproval[];
  evidence: EvidenceRecord[];
  auditLog: AuditLogEntry[];
  standlyActionStatuses: Record<string, { state: "approved" | "rejected"; decidedBy: string; decidedAt: string; auditId: string }>;
};

export const SEED_LEDGER: SyntheticLedgerState = {
  version: 1,
  kpis: [
    {
      id: "kpi-emissions",
      label: "FY26 Net Emissions",
      value: "42,810",
      unit: "tCO2e",
      note: "Scope 1 (6,420) · Scope 2 (11,190) · Scope 3 (25,200)",
      domain: "emissions",
      evidenceId: "EV-EM-2026-Q4",
    },
    {
      id: "kpi-batches",
      label: "Available Credit Batches",
      value: "18,450",
      unit: "tCO2e",
      note: "6 verified registry lots across 3 standards",
      domain: "credit_batch",
      evidenceId: "EV-CB-2026-POOL",
    },
    {
      id: "kpi-orders",
      label: "Active B2B Orders",
      value: "9,200",
      unit: "tCO2e",
      note: "3 enterprise allocations awaiting settlement",
      domain: "order",
      evidenceId: "EV-OR-2026-014",
    },
    {
      id: "kpi-retirements",
      label: "Retired Credits (YTD)",
      value: "12,640",
      unit: "tCO2e",
      note: "100% registry-serialized certificates issued",
      domain: "retirement",
      evidenceId: "EV-RT-2026-089",
      tone: "pos",
    },
    {
      id: "kpi-mrv",
      label: "MRV Verified Coverage",
      value: "94.2%",
      unit: "verified",
      note: "Round MRV-2026-R4 · 142 sample plots audited",
      domain: "mrv_round",
      evidenceId: "EV-MRV-2026-R4",
    },
  ],
  batches: [
    {
      id: "CB-VCS-2024-01",
      projectName: "Deccan Biochar Kiln Network",
      registry: "Verra VCS",
      vintage: "2024",
      region: "Telangana, IN",
      methodology: "VM0044 Biochar Utilization",
      availableTco2e: 4800,
      unitPriceUsd: 118,
      status: "available",
      serialRange: "VCS-2024-IN-3912-0001..4800",
      evidenceId: "EV-CB-VCS-01",
    },
    {
      id: "CB-GS-2024-02",
      projectName: "Malabar Mangrove Restoration",
      registry: "Gold Standard",
      vintage: "2024",
      region: "Kerala, IN",
      methodology: "GS-TPDDTEC Blue Carbon",
      availableTco2e: 3650,
      unitPriceUsd: 42,
      status: "available",
      serialRange: "GS-2024-IN-8841-0001..3650",
      evidenceId: "EV-CB-GS-02",
    },
    {
      id: "CB-PURO-2025-03",
      projectName: "Nordic Timber Mineralization",
      registry: "Puro.earth",
      vintage: "2025",
      region: "Oulu, FI",
      methodology: "Puro Geologically Stored Carbon",
      availableTco2e: 2400,
      unitPriceUsd: 165,
      status: "allocated",
      serialRange: "PURO-2025-FI-1102-0001..2400",
      evidenceId: "EV-CB-PURO-03",
    },
    {
      id: "CB-VCS-2023-04",
      projectName: "Sahyadri Regenerative Agroforestry",
      registry: "Verra VCS",
      vintage: "2023",
      region: "Maharashtra, IN",
      methodology: "VM0042 Improved Agricultural Land",
      availableTco2e: 4100,
      unitPriceUsd: 29,
      status: "available",
      serialRange: "VCS-2023-IN-2044-0001..4100",
      evidenceId: "EV-CB-VCS-04",
    },
    {
      id: "CB-GS-2025-05",
      projectName: "Rift Valley Geothermal Steam",
      registry: "Gold Standard",
      vintage: "2025",
      region: "Nakuru, KE",
      methodology: "GS-ACM0002 Grid Renewable",
      availableTco2e: 2100,
      unitPriceUsd: 24,
      status: "under_mrv",
      serialRange: "GS-2025-KE-5509-0001..2100",
      evidenceId: "EV-MRV-2026-R4",
    },
    {
      id: "CB-PURO-2023-06",
      projectName: "Baltic Enhanced Rock Weathering",
      registry: "Puro.earth",
      vintage: "2023",
      region: "Tartu, EE",
      methodology: "Puro Terrestrial Storage",
      availableTco2e: 1400,
      unitPriceUsd: 152,
      status: "retired",
      serialRange: "PURO-2023-EE-0718-0001..1400",
      evidenceId: "EV-RT-2026-089",
    },
  ],
  approvals: [
    {
      id: "APR-2026-101",
      kind: "retirement_request",
      title: "B2B Retirement Request · Northstar Logistics",
      counterparty: "Northstar Logistics GmbH",
      entityId: "RET-2026-091",
      entityType: "retirement",
      amountTco2e: 1850,
      description: "Retire 1,850 tCO2e from Deccan Biochar (VCS 2024) against Northstar FY26 Scope 1 fleet residual emissions.",
      executes: "Locks serial block VCS-2024-IN-3912-0001..1850 in the synthetic ledger and issues retirement certificate RET-2026-091.",
      status: "proposed",
      requestedBy: "Aarav Kulkarni",
      requestedAt: "2026-12-26T06:15:00Z",
      evidenceIds: ["EV-EM-2026-Q4", "EV-CB-VCS-01", "EV-RT-2026-089"],
    },
    {
      id: "APR-2026-102",
      kind: "batch_allocation",
      title: "B2B Order Allocation · Kestrel Cloud Systems",
      counterparty: "Kestrel Cloud Systems",
      entityId: "ORD-2026-014",
      entityType: "order",
      amountTco2e: 2400,
      description: "Allocate 2,400 tCO2e Nordic Timber Mineralization (Puro.earth 2025) to Q4 enterprise forward contract.",
      executes: "Reserves serial block PURO-2025-FI-1102-0001..2400 for settlement under order ORD-2026-014.",
      status: "proposed",
      requestedBy: "Neha Subramanian",
      requestedAt: "2026-12-26T06:40:00Z",
      evidenceIds: ["EV-OR-2026-014", "EV-CB-PURO-03"],
    },
    {
      id: "APR-2026-103",
      kind: "mrv_signoff",
      title: "MRV Round R4 Verification Sign-off",
      counterparty: "Bureau Veritas Carbon Desk",
      entityId: "MRV-2026-R4",
      entityType: "mrv_round",
      amountTco2e: 2100,
      description: "Accept third-party satellite + field verification for Rift Valley Geothermal Steam (2,100 tCO2e).",
      executes: "Promotes batch CB-GS-2025-05 from under_mrv to available in the synthetic ledger.",
      status: "proposed",
      requestedBy: "Rohan Iyer",
      requestedAt: "2026-12-26T07:05:00Z",
      evidenceIds: ["EV-MRV-2026-R4"],
    },
  ],
  evidence: [
    {
      id: "EV-EM-2026-Q4",
      domain: "emissions",
      entityId: "INV-FY26-Q4",
      title: "FY26 Consolidated Corporate GHG Inventory",
      metricLabel: "FY26 Net Emissions",
      metricValue: "42,810 tCO2e",
      calculationBasis: "Sum of facility meter fuel combustion (6,420 tCO2e), market-based grid electricity (11,190 tCO2e), and supplier spend + logistics activity factors (25,200 tCO2e).",
      methodology: "GHG Protocol Corporate Standard + DEFRA 2026 / eGRID emission factors",
      verifiedBy: "DNV Assurance (Limited Assurance)",
      recordedAt: "2026-12-20T14:30:00Z",
      documents: [
        { id: "DOC-EM-01", title: "FY26 Scope 1 & 2 Meter Ledger", kind: "spreadsheet", reference: "sha256:9f1a4c8e", recordedAt: "2026-12-18T09:00:00Z" },
        { id: "DOC-EM-02", title: "Scope 3 Freight & Cloud Factor Table", kind: "calculation", reference: "sha256:3b7e2d10", recordedAt: "2026-12-19T16:20:00Z" },
      ],
      relatedEvidenceIds: ["EV-RT-2026-089", "EV-MRV-2026-R4"],
    },
    {
      id: "EV-CB-2026-POOL",
      domain: "credit_batch",
      entityId: "POOL-2026",
      title: "Active Registry Credit Batch Inventory",
      metricLabel: "Available Credit Batches",
      metricValue: "18,450 tCO2e",
      calculationBasis: "Sum of issued, unretired serial blocks held in Verdo custody across Verra VCS (8,900), Gold Standard (5,750), and Puro.earth (3,800).",
      methodology: "Registry custody reconciliation against serial range manifests",
      verifiedBy: "Verdo Treasury Operations",
      recordedAt: "2026-12-25T18:00:00Z",
      documents: [
        { id: "DOC-CB-01", title: "Verra VCS Custody Manifest Q4", kind: "registry_export", reference: "VCS-CUST-2026Q4", recordedAt: "2026-12-24T11:10:00Z" },
        { id: "DOC-CB-02", title: "Gold Standard & Puro Serial Reconciliation", kind: "reconciliation", reference: "GS-PURO-2026Q4", recordedAt: "2026-12-25T17:45:00Z" },
      ],
      relatedEvidenceIds: ["EV-CB-VCS-01", "EV-CB-GS-02", "EV-CB-PURO-03"],
    },
    {
      id: "EV-CB-VCS-01",
      domain: "credit_batch",
      entityId: "CB-VCS-2024-01",
      title: "Deccan Biochar Kiln Network · Lot 2024-01",
      metricLabel: "Batch Available Volume",
      metricValue: "4,800 tCO2e",
      calculationBasis: "6,200 tCO2e verified kiln pyrolysis output minus 1,400 tCO2e previously retired; H/Corg ratio 0.41 verified across 18 kiln batches.",
      methodology: "Verra VM0044 Biochar Utilization in Soil and Non-Soil Applications",
      verifiedBy: "SCS Global Services",
      recordedAt: "2026-12-12T10:00:00Z",
      documents: [
        { id: "DOC-VCS-01", title: "VM0044 Verification Statement", kind: "certificate", reference: "VCS-3912-VER-24", recordedAt: "2026-12-10T08:30:00Z" },
        { id: "DOC-VCS-02", title: "Biochar Lab H/Corg Assay Report", kind: "lab_report", reference: "LAB-HYD-8812", recordedAt: "2026-12-11T12:15:00Z" },
      ],
      relatedEvidenceIds: ["EV-CB-2026-POOL", "EV-RT-2026-089"],
    },
    {
      id: "EV-CB-GS-02",
      domain: "credit_batch",
      entityId: "CB-GS-2024-02",
      title: "Malabar Mangrove Restoration · Lot 2024-02",
      metricLabel: "Batch Available Volume",
      metricValue: "3,650 tCO2e",
      calculationBasis: "Biomass carbon stock increment across 410 ha estuarine plots with 15% buffer pool deduction applied.",
      methodology: "Gold Standard Blue Carbon Afforestation & Reforestation",
      verifiedBy: "TÜV SÜD Carbon Verification",
      recordedAt: "2026-12-14T11:20:00Z",
      documents: [
        { id: "DOC-GS-02", title: "Gold Standard Issuance Notice #8841", kind: "registry_export", reference: "GS-8841-ISS", recordedAt: "2026-12-14T11:00:00Z" },
      ],
      relatedEvidenceIds: ["EV-CB-2026-POOL"],
    },
    {
      id: "EV-CB-PURO-03",
      domain: "credit_batch",
      entityId: "CB-PURO-2025-03",
      title: "Nordic Timber Mineralization · Lot 2025-03",
      metricLabel: "Allocated Volume",
      metricValue: "2,400 tCO2e",
      calculationBasis: "2,400 CORCs issued from verified carbonate mineralization reactors; 100% durability > 1,000 years.",
      methodology: "Puro.earth Geologically Stored Carbon v2.3",
      verifiedBy: "DNV Business Assurance Finland",
      recordedAt: "2026-12-21T09:15:00Z",
      documents: [
        { id: "DOC-PURO-03", title: "CORC Registry Serial Extract", kind: "registry_export", reference: "PURO-1102-CORC", recordedAt: "2026-12-21T09:00:00Z" },
      ],
      relatedEvidenceIds: ["EV-OR-2026-014", "EV-CB-2026-POOL"],
    },
    {
      id: "EV-CB-VCS-04",
      domain: "credit_batch",
      entityId: "CB-VCS-2023-04",
      title: "Sahyadri Regenerative Agroforestry · Lot 2023-04",
      metricLabel: "Batch Available Volume",
      metricValue: "4,100 tCO2e",
      calculationBasis: "Soil organic carbon delta measured via 96 core samples with 20% uncertainty haircut.",
      methodology: "Verra VM0042 Methodology for Improved Agricultural Land Management",
      verifiedBy: "Aster Global Environmental",
      recordedAt: "2026-11-29T13:45:00Z",
      documents: [
        { id: "DOC-VCS-04", title: "VM0042 Soil Sampling Audit", kind: "field_report", reference: "VCS-2044-SOC", recordedAt: "2026-11-28T15:00:00Z" },
      ],
      relatedEvidenceIds: ["EV-CB-2026-POOL"],
    },
    {
      id: "EV-OR-2026-014",
      domain: "order",
      entityId: "ORD-2026-014",
      title: "Enterprise B2B Order Book · Q4 Settlement",
      metricLabel: "Active B2B Orders",
      metricValue: "9,200 tCO2e",
      calculationBasis: "Three executed B2B purchase orders: Kestrel Cloud (2,400 tCO2e), Northstar Logistics (3,800 tCO2e), and Meridian Rail (3,000 tCO2e).",
      methodology: "Signed order confirmations matched against reserved credit batch serials",
      verifiedBy: "Verdo Commercial Desk",
      recordedAt: "2026-12-24T16:10:00Z",
      documents: [
        { id: "DOC-OR-01", title: "Kestrel Cloud Forward Confirmation", kind: "contract", reference: "PO-KCS-2026-014", recordedAt: "2026-12-22T10:30:00Z" },
        { id: "DOC-OR-02", title: "Order-to-Serial Allocation Schedule", kind: "ledger_sheet", reference: "ALLOC-2026-Q4", recordedAt: "2026-12-24T16:00:00Z" },
      ],
      relatedEvidenceIds: ["EV-CB-PURO-03", "EV-RT-2026-089"],
    },
    {
      id: "EV-RT-2026-089",
      domain: "retirement",
      entityId: "RET-2026-089",
      title: "YTD Registry Retirement Certificates",
      metricLabel: "Retired Credits (YTD)",
      metricValue: "12,640 tCO2e",
      calculationBasis: "Cumulative permanent retirements across 11 beneficiary certificates; zero double-counting verified against registry serial retirement logs.",
      methodology: "Irrevocable registry retirement confirmation with beneficiary attestation",
      verifiedBy: "Verdo Governance & Registry Ledger",
      recordedAt: "2026-12-25T12:00:00Z",
      documents: [
        { id: "DOC-RT-01", title: "Retirement Certificate Bundle FY26", kind: "certificate", reference: "RET-BUNDLE-FY26", recordedAt: "2026-12-25T11:50:00Z" },
      ],
      relatedEvidenceIds: ["EV-EM-2026-Q4", "EV-CB-VCS-01"],
    },
    {
      id: "EV-MRV-2026-R4",
      domain: "mrv_round",
      entityId: "MRV-2026-R4",
      title: "MRV Verification Round R4 (Q4 2026)",
      metricLabel: "MRV Verified Coverage",
      metricValue: "94.2%",
      calculationBasis: "142 of 151 monitored project plots passed Sentinel-2 canopy & kiln telemetry cross-checks within ±3.5% tolerance.",
      methodology: "ISO 14064-3 Verification & Remote Sensing Cross-Validation",
      verifiedBy: "Bureau Veritas Carbon Desk",
      recordedAt: "2026-12-26T05:30:00Z",
      documents: [
        { id: "DOC-MRV-01", title: "MRV-2026-R4 Telemetry & Field Audit", kind: "audit_report", reference: "BV-MRV-2026-R4", recordedAt: "2026-12-26T05:15:00Z" },
      ],
      relatedEvidenceIds: ["EV-CB-2026-POOL", "EV-EM-2026-Q4"],
    },
  ],
  auditLog: [
    {
      id: "AUD-2026-0001",
      actor: "Meera Deshmukh (Carbon Ops)",
      timestamp: "2026-12-24T10:12:00Z",
      entityId: "RET-2026-089",
      entityType: "retirement",
      action: "approve",
      beforeStatus: "proposed",
      afterStatus: "approved",
      evidenceIds: ["EV-RT-2026-089", "EV-CB-VCS-01"],
      summary: "Approved Q4 retirement certificate batch RET-2026-089 (1,400 tCO2e) after serial check.",
    },
    {
      id: "AUD-2026-0002",
      actor: "Vikramaditya Bose (Desk Lead)",
      timestamp: "2026-12-25T14:40:00Z",
      entityId: "MRV-2026-R3",
      entityType: "mrv_round",
      action: "approve",
      beforeStatus: "under_mrv",
      afterStatus: "approved",
      evidenceIds: ["EV-MRV-2026-R4"],
      summary: "Signed off MRV Round R3 plot verification report for Malabar Mangrove Restoration.",
    },
  ],
  standlyActionStatuses: {},
};
