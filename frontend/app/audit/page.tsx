import type { Metadata } from "next";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import { VerdoEmptyState } from "@/components/verdo/StateViews";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoFilterBar from "@/components/verdo/VerdoFilterBar";
import VerdoTable, { type VerdoColumn } from "@/components/verdo/VerdoTable";
import { queryAuditLog, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Audit Log",
};

const COLUMNS: VerdoColumn[] = [
  { key: "id", label: "Entry & timestamp" },
  { key: "actor", label: "Actor" },
  { key: "action", label: "Action" },
  { key: "target", label: "Target" },
  { key: "summary", label: "Summary" },
  { key: "evidence", label: "Evidence", numeric: true },
];

export default async function AuditPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const action = readParam(params, "action");
  const actor = readParam(params, "actor");

  const data = queryAuditLog({ q, action, actor });

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">IMMUTABLE DESK LEDGER</span>
          <h1>Audit log</h1>
          <p className="verdo-lede">
            Append-only chronological record of carbon desk approvals, holds, retirement submissions, allocations, and verification sign-offs.
          </p>
        </div>
        <div className="verdo-head-meta">
          <EvidenceLink evidenceId="EV-122" context="total audit entries" showId>
            {data.totalCount} entries
          </EvidenceLink>
        </div>
      </header>

      <VerdoFilterBar
        searchPlaceholder="Search audit ID, target, actor, summary, or evidence ID"
        currentQuery={q}
        selects={[
          {
            param: "actor",
            label: "Actor",
            current: actor,
            options: data.actors.map((a) => ({ value: a, label: a })),
          },
        ]}
        pills={{
          param: "action",
          label: "Audit action",
          current: action,
          options: data.actions.map((a) => ({ value: a, label: formatStatusLabel(a) })),
        }}
        resultCount={data.rows.length}
        totalCount={data.totalCount}
        entityLabel="audit entries"
      />

      {data.rows.length === 0 ? (
        <VerdoEmptyState
          title="No audit entries match these filters"
          description="Clear the actor, action, or search filter to inspect the complete append-only ledger."
          resetHref="/audit"
        />
      ) : (
        <VerdoTable caption="Immutable carbon desk audit log" columns={COLUMNS}>
          {data.rows.map((entry) => (
            <tr key={entry.id}>
              <td>
                <div className="mono cell-name">{entry.id}</div>
                <div className="cell-sub">{entry.timestamp}</div>
              </td>
              <td>
                <div className="cell-name">{entry.actor}</div>
                <div className="cell-sub">{entry.role}</div>
              </td>
              <td>
                <StatusTag status={entry.action} />
              </td>
              <td>
                <div className="mono">{entry.targetId}</div>
                <div className="cell-sub">{entry.targetType}</div>
              </td>
              <td>
                <div>{entry.summary}</div>
                <div className="cell-sub">{entry.hash}</div>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={entry.evidenceId} context={`${entry.id} provenance`}>
                  {entry.evidenceId}
                </EvidenceLink>
              </td>
            </tr>
          ))}
        </VerdoTable>
      )}
    </div>
  );
}
