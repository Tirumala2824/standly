import type { Metadata } from "next";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import { VerdoEmptyState } from "@/components/verdo/StateViews";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoFilterBar from "@/components/verdo/VerdoFilterBar";
import VerdoTable, { type VerdoColumn } from "@/components/verdo/VerdoTable";
import { formatNumber, queryMrvRounds, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "MRV Rounds",
};

const COLUMNS: VerdoColumn[] = [
  { key: "project", label: "MRV round & project" },
  { key: "verifier", label: "Verifier & method" },
  { key: "plots", label: "Sampled units", numeric: true },
  { key: "confidence", label: "Confidence", numeric: true },
  { key: "variance", label: "Variance tCO2e", numeric: true },
  { key: "due", label: "Due date" },
  { key: "status", label: "Status" },
];

export default async function MrvPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const status = readParam(params, "status");
  const verifier = readParam(params, "verifier");

  const data = queryMrvRounds({ q, status, verifier });

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">MEASUREMENT, REPORTING & VERIFICATION</span>
          <h1>MRV rounds</h1>
          <p className="verdo-lede">
            Remote sensing, laboratory mass-balance, and field plot verification cycles linked to credit batch issuance eligibility.
          </p>
        </div>
        <div className="verdo-head-meta">
          <EvidenceLink evidenceId="EV-120" context="MRV anomaly report" showId>
            {data.rows.length} rounds tracked
          </EvidenceLink>
        </div>
      </header>

      <VerdoFilterBar
        searchPlaceholder="Search MRV ID, project, batch, verifier, or method"
        currentQuery={q}
        selects={[
          {
            param: "verifier",
            label: "Verifier",
            current: verifier,
            options: data.verifiers.map((v) => ({ value: v, label: v })),
          },
        ]}
        pills={{
          param: "status",
          label: "MRV status",
          current: status,
          options: data.statuses.map((s) => ({ value: s, label: formatStatusLabel(s) })),
        }}
        resultCount={data.rows.length}
        totalCount={data.totalCount}
        entityLabel="MRV rounds"
      />

      {data.rows.length === 0 ? (
        <VerdoEmptyState
          title="No MRV rounds match these filters"
          description="Clear the verifier or status filter to inspect all measurement and verification cycles."
          resetHref="/mrv"
        />
      ) : (
        <VerdoTable caption="MRV verification rounds" columns={COLUMNS}>
          {data.rows.map((row) => (
            <tr key={row.id}>
              <td>
                <div className="cell-name">{row.projectName}</div>
                <div className="cell-sub">
                  {row.id} · {row.batchId} · {row.cycle}
                </div>
              </td>
              <td>
                <div>{row.verifier}</div>
                <div className="cell-sub">{row.method}</div>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} sampled units`}>
                  {row.sampledPlots}
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} confidence score`}>
                  {formatNumber(row.confidencePct)}%
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} tonnage variance`}>
                  {row.varianceTonnes > 0 ? `+${row.varianceTonnes}` : row.varianceTonnes} tCO2e
                </EvidenceLink>
              </td>
              <td className="mono">{row.dueDate}</td>
              <td>
                <StatusTag status={row.status} />
              </td>
            </tr>
          ))}
        </VerdoTable>
      )}
    </div>
  );
}
