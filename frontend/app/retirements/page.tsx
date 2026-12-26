import type { Metadata } from "next";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import { VerdoEmptyState } from "@/components/verdo/StateViews";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoFilterBar from "@/components/verdo/VerdoFilterBar";
import VerdoTable, { type VerdoColumn } from "@/components/verdo/VerdoTable";
import { formatTonnes, queryRetirements, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Retirements",
};

const COLUMNS: VerdoColumn[] = [
  { key: "id", label: "Retirement & beneficiary" },
  { key: "serial", label: "Serial range & batch" },
  { key: "registry", label: "Registry" },
  { key: "tonnes", label: "Volume", numeric: true },
  { key: "certificate", label: "Certificate" },
  { key: "status", label: "Status" },
];

export default async function RetirementsPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const status = readParam(params, "status");
  const registry = readParam(params, "registry");

  const data = queryRetirements({ q, status, registry });

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">REGISTRY CANCELLATION LEDGER</span>
          <h1>Retirements</h1>
          <p className="verdo-lede">
            Permanent carbon credit retirement instructions, serial block ranges, beneficiary claims, and issued registry certificates.
          </p>
        </div>
        <div className="verdo-head-meta">
          <EvidenceLink evidenceId="EV-116" context="filtered retirement total" showId>
            {formatTonnes(data.totalTonnes)}
          </EvidenceLink>
        </div>
      </header>

      <VerdoFilterBar
        searchPlaceholder="Search retirement ID, beneficiary, serial range, or certificate"
        currentQuery={q}
        selects={[
          {
            param: "registry",
            label: "Registry",
            current: registry,
            options: data.registries.map((r) => ({ value: r, label: r })),
          },
        ]}
        pills={{
          param: "status",
          label: "Retirement status",
          current: status,
          options: data.statuses.map((s) => ({ value: s, label: formatStatusLabel(s) })),
        }}
        resultCount={data.rows.length}
        totalCount={data.totalCount}
        entityLabel="retirements"
      />

      {data.rows.length === 0 ? (
        <VerdoEmptyState
          title="No retirements match these filters"
          description="Clear the registry or status filter to inspect all retirement instructions and certificates."
          resetHref="/retirements"
        />
      ) : (
        <VerdoTable caption="Registry retirement ledger" columns={COLUMNS}>
          {data.rows.map((row) => (
            <tr key={row.id}>
              <td>
                <div className="cell-name">{row.beneficiary}</div>
                <div className="cell-sub">
                  {row.id} · {row.orderId} · {row.requestedAt}
                </div>
              </td>
              <td>
                <div className="mono">{row.serialRange}</div>
                <div className="cell-sub">
                  {row.batchId} · {row.reason}
                </div>
              </td>
              <td>{row.registry}</td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} retired tonnes`}>
                  {formatTonnes(row.tonnes)}
                </EvidenceLink>
              </td>
              <td className="mono">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} certificate`}>
                  {row.certificateRef}
                </EvidenceLink>
              </td>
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
