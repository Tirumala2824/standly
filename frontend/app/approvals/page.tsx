import type { Metadata } from "next";
import ApprovalQueueClient from "@/components/verdo/ApprovalQueueClient";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import { VerdoEmptyState } from "@/components/verdo/StateViews";
import { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoFilterBar from "@/components/verdo/VerdoFilterBar";
import { queryApprovals, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Approvals Queue",
};

export default async function ApprovalsPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const status = readParam(params, "status");
  const kind = readParam(params, "kind");

  const data = queryApprovals({ q, status, kind });

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">DESK SIGN-OFF & GOVERNANCE</span>
          <h1>Approvals queue</h1>
          <p className="verdo-lede">
            Human sign-off required for permanent credit retirements, above-threshold B2B allocations, and MRV cycle closures. Every decision appends an immutable audit log entry.
          </p>
        </div>
        <div className="verdo-head-meta">
          <EvidenceLink evidenceId="EV-115" context="pending approvals count" showId>
            {data.pendingCount} pending
          </EvidenceLink>
        </div>
      </header>

      <VerdoFilterBar
        searchPlaceholder="Search approval ID, target, counterparty, or requestor"
        currentQuery={q}
        selects={[
          {
            param: "kind",
            label: "Approval type",
            current: kind,
            options: data.kinds.map((k) => ({ value: k, label: formatStatusLabel(k) })),
          },
        ]}
        pills={{
          param: "status",
          label: "Queue status",
          current: status,
          options: data.statuses.map((s) => ({ value: s, label: formatStatusLabel(s) })),
        }}
        resultCount={data.rows.length}
        totalCount={data.totalCount}
        entityLabel="approvals"
      />

      {data.rows.length === 0 ? (
        <VerdoEmptyState
          title="No approval items match these filters"
          description="Clear the approval type or status filter to inspect pending and decided items."
          resetHref="/approvals"
        />
      ) : (
        <ApprovalQueueClient items={data.rows} />
      )}
    </div>
  );
}
