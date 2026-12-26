"use client";

import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
import ApprovalBar from "@/components/ApprovalBar";
import DataTableContainer from "@/components/DataTableContainer";
import DetailDrawer from "@/components/DetailDrawer";
import LoadingSkeleton from "@/components/LoadingSkeleton";
import { Tag } from "@/components/Tags";

export type SyntheticBatchRow = {
  id: string;
  project: string;
  methodology: string;
  vintage: number;
  tonnes: number;
  status: "verified" | "pending_mrv" | "on_hold";
  evidenceSummary: string;
  mrvRound: string;
};

export const SYNTHETIC_BATCHES: readonly SyntheticBatchRow[] = [
  {
    id: "VRD-2026-014",
    project: "Kaveri Biochar Kiln 04",
    methodology: "Puro Biochar v3",
    vintage: 2026,
    tonnes: 1420,
    status: "pending_mrv",
    evidenceSummary: "Lab H/Corg ratio 0.41 verified across 14 kiln runs with sealed weighbridge tickets.",
    mrvRound: "MRV-2026-Q4",
  },
  {
    id: "VRD-2026-019",
    project: "Deccan Basalt Weathering Plot B",
    methodology: "Isometric ERW v2",
    vintage: 2026,
    tonnes: 890,
    status: "verified",
    evidenceSummary: "Soil porewater alkalinity and ICP-MS leachate series reconciled with quarry invoices.",
    mrvRound: "MRV-2026-Q4",
  },
  {
    id: "VRD-2026-022",
    project: "Konkan Direct Air Capture Unit 2",
    methodology: "Direct Air Capture v1",
    vintage: 2026,
    tonnes: 540,
    status: "on_hold",
    evidenceSummary: "Awaiting grid emission factor attestation for December meter interval.",
    mrvRound: "MRV-2026-Q4",
  },
];

function statusTone(status: SyntheticBatchRow["status"]): "pos" | "warn" | "neg" {
  if (status === "verified") return "pos";
  if (status === "pending_mrv") return "warn";
  return "neg";
}

function statusLabel(status: SyntheticBatchRow["status"]): string {
  if (status === "verified") return "Verified";
  if (status === "pending_mrv") return "Pending MRV";
  return "On hold";
}

export default function StatePrimitivesWorkbench({
  initialStatus,
  initialQuery,
  previewLoading,
}: {
  initialStatus: string;
  initialQuery: string;
  previewLoading: boolean;
}) {
  const router = useRouter();
  const [selectedBatch, setSelectedBatch] = useState<SyntheticBatchRow | null>(null);
  const [decisions, setDecisions] = useState<Record<string, string>>({});
  const triggerRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());
  const activeTriggerRef = useRef<HTMLElement | null>(null);

  const normalizedQuery = initialQuery.trim().toLowerCase();
  const filtered = SYNTHETIC_BATCHES.filter((row) => {
    if (initialStatus && initialStatus !== "all" && row.status !== initialStatus) {
      return false;
    }
    if (normalizedQuery) {
      const hay = `${row.id} ${row.project} ${row.methodology} ${row.mrvRound}`.toLowerCase();
      if (!hay.includes(normalizedQuery)) return false;
    }
    return true;
  });

  if (previewLoading) {
    return (
      <LoadingSkeleton
        variant="overview"
        label="Loading"
        heading="Loading Verdo credit batches…"
        description="Preparing synthetic ledger metrics, batch inventory, and MRV verification queues."
      />
    );
  }

  return (
    <div className="stack-lg">
      <header className="page-head">
        <div>
          <span className="eyebrow">Verdo carbon desk · synthetic state workbench</span>
          <h1>Credit batch ledger</h1>
          <p className="lede">
            Local synthetic ledger fixture exercising Verdo loading skeletons, empty-filter recovery, evidence drawers,
            keyboard-safe approval controls, and route error boundaries.
          </p>
        </div>
        <div className="head-controls">
          <button
            type="button"
            className="btn-ghost"
            onClick={() => router.replace("/state-primitives?status=verified&query=no-match-batch")}
          >
            Apply empty filter
          </button>
          <button
            type="button"
            className="btn-ghost"
            onClick={() => router.push("/state-primitives?fail=1")}
          >
            Simulate route error
          </button>
        </div>
      </header>

      <section className="panel" aria-labelledby="ledger-batches-h">
        <div className="panel-head">
          <h2 id="ledger-batches-h">Credit batches</h2>
          <span className="count">{filtered.length} shown</span>
        </div>

        <DataTableContainer
          labelledBy="ledger-batches-h"
          isEmpty={filtered.length === 0}
          statusAnnouncement={`Showing ${filtered.length} of ${SYNTHETIC_BATCHES.length} credit batches.`}
          emptyState={{
            title: "No credit batches match these filters",
            description: "Clear URL filter parameters to restore all synthetic Verdo credit batches.",
            resetLabel: "Reset filters",
            filterParamKeys: ["status", "query"],
          }}
          columns={[
            { label: "Batch ID" },
            { label: "Project" },
            { label: "Methodology" },
            { label: "Tonnes (tCO2e)", className: "num" },
            { label: "Status" },
            { label: "Evidence" },
          ]}
        >
          {filtered.map((row) => (
            <tr key={row.id}>
              <td className="mono">{row.id}</td>
              <td className="cell-name">{row.project}</td>
              <td>{row.methodology}</td>
              <td className="mono num">{row.tonnes.toLocaleString("en-US")}</td>
              <td>
                <Tag tone={statusTone(row.status)}>
                  {decisions[row.id] ? `${statusLabel(row.status)} · ${decisions[row.id]}` : statusLabel(row.status)}
                </Tag>
              </td>
              <td>
                <button
                  ref={(el) => {
                    triggerRefs.current.set(row.id, el);
                  }}
                  type="button"
                  className="btn-ghost btn-sm"
                  onClick={() => {
                    activeTriggerRef.current = triggerRefs.current.get(row.id) ?? null;
                    setSelectedBatch(row);
                  }}
                >
                  Inspect evidence
                </button>
              </td>
            </tr>
          ))}
        </DataTableContainer>
      </section>

      <section className="panel" aria-labelledby="approval-demo-h">
        <div className="panel-head">
          <h2 id="approval-demo-h">Desk approval controls</h2>
          <span className="count">{SYNTHETIC_BATCHES[0].id}</span>
        </div>
        <ApprovalBar
          label="Batch approval controls"
          itemLabel={SYNTHETIC_BATCHES[0].id}
          selectedActionId={decisions[SYNTHETIC_BATCHES[0].id] ?? null}
          onDecision={(actionId) => {
            setDecisions((prev) => ({ ...prev, [SYNTHETIC_BATCHES[0].id]: actionId }));
          }}
        />
      </section>

      <DetailDrawer
        open={selectedBatch !== null}
        onClose={() => setSelectedBatch(null)}
        title={selectedBatch ? `${selectedBatch.id} — ${selectedBatch.project}` : "Batch evidence"}
        eyebrow={selectedBatch ? `${selectedBatch.mrvRound} · ${selectedBatch.methodology}` : undefined}
        description="Inspect source MRV evidence and record a Verdo desk approval decision."
        triggerRef={activeTriggerRef}
        footer={
          selectedBatch ? (
            <ApprovalBar
              label={`Approval controls for ${selectedBatch.id}`}
              itemLabel={selectedBatch.id}
              selectedActionId={decisions[selectedBatch.id] ?? null}
              onDecision={(actionId) => {
                setDecisions((prev) => ({ ...prev, [selectedBatch.id]: actionId }));
              }}
            />
          ) : null
        }
      >
        {selectedBatch ? (
          <dl className="kv-list">
            <div>
              <dt>Batch identifier</dt>
              <dd className="mono">{selectedBatch.id}</dd>
            </div>
            <div>
              <dt>Verified volume</dt>
              <dd className="mono">{selectedBatch.tonnes.toLocaleString("en-US")} tCO2e</dd>
            </div>
            <div>
              <dt>Source evidence</dt>
              <dd>{selectedBatch.evidenceSummary}</dd>
            </div>
          </dl>
        ) : null}
      </DetailDrawer>
    </div>
  );
}
