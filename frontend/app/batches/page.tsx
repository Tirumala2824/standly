import type { Metadata } from "next";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import { VerdoEmptyState } from "@/components/verdo/StateViews";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoFilterBar from "@/components/verdo/VerdoFilterBar";
import VerdoTable, { type VerdoColumn } from "@/components/verdo/VerdoTable";
import { formatNumber, formatTonnes, formatUsd, queryBatches, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Credit Batches",
};

const COLUMNS: VerdoColumn[] = [
  { key: "project", label: "Batch & project" },
  { key: "registry", label: "Registry & methodology" },
  { key: "vintage", label: "Vintage", numeric: true },
  { key: "available", label: "Available", numeric: true },
  { key: "allocated", label: "Allocated", numeric: true },
  { key: "buffer", label: "Buffer", numeric: true },
  { key: "price", label: "Unit price", numeric: true },
  { key: "status", label: "Status" },
];

export default async function BatchesPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const registry = readParam(params, "registry");
  const methodology = readParam(params, "methodology");
  const status = readParam(params, "status");

  const data = queryBatches({ q, registry, methodology, status });

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">REGISTRY SERIAL INVENTORY</span>
          <h1>Credit batches</h1>
          <p className="verdo-lede">
            Verified carbon credit batches across Verra VCS, Gold Standard, Puro.earth, and Isometric with buffer pool coverage and live allocation balances.
          </p>
        </div>
        <div className="verdo-head-meta">
          <EvidenceLink evidenceId="EV-122" context="filtered available credits" showId>
            {formatTonnes(data.availableTonnes)} available
          </EvidenceLink>
        </div>
      </header>

      <VerdoFilterBar
        searchPlaceholder="Search batch ID, project, country, or vintage"
        currentQuery={q}
        selects={[
          {
            param: "registry",
            label: "Registry",
            current: registry,
            options: data.registries.map((r) => ({ value: r, label: r })),
          },
          {
            param: "methodology",
            label: "Methodology",
            current: methodology,
            options: data.methodologies.map((m) => ({ value: m, label: m })),
          },
        ]}
        pills={{
          param: "status",
          label: "Batch status",
          current: status,
          options: data.statuses.map((s) => ({ value: s, label: formatStatusLabel(s) })),
        }}
        resultCount={data.rows.length}
        totalCount={data.totalCount}
        entityLabel="credit batches"
      />

      {data.rows.length === 0 ? (
        <VerdoEmptyState
          title="No credit batches match these filters"
          description="Try clearing the registry, methodology, or status filter to inspect all inventory batches."
          resetHref="/batches"
        />
      ) : (
        <VerdoTable caption="Carbon credit batches inventory" columns={COLUMNS}>
          {data.rows.map((row) => (
            <tr key={row.id}>
              <td>
                <div className="cell-name">{row.projectName}</div>
                <div className="cell-sub">
                  {row.id} · {row.country}
                </div>
              </td>
              <td>
                <div>{row.registry}</div>
                <div className="cell-sub">{row.methodology}</div>
              </td>
              <td className="num mono">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} vintage`}>
                  {row.vintage}
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} available tonnes`}>
                  {formatTonnes(row.availableTonnes)}
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} allocated tonnes`}>
                  {formatTonnes(row.allocatedTonnes)}
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} buffer pool`}>
                  {formatNumber(row.bufferPoolPct)}%
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} unit price`}>
                  {formatUsd(row.unitPriceUsd)}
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
