import type { Metadata } from "next";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import { VerdoEmptyState } from "@/components/verdo/StateViews";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoFilterBar from "@/components/verdo/VerdoFilterBar";
import VerdoTable, { type VerdoColumn } from "@/components/verdo/VerdoTable";
import { formatTonnes, queryInventories, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Emissions Inventories",
};

const COLUMNS: VerdoColumn[] = [
  { key: "id", label: "Inventory" },
  { key: "scope", label: "Scope" },
  { key: "category", label: "Category & methodology" },
  { key: "tonnes", label: "Current tCO2e", numeric: true },
  { key: "prior", label: "Prior period", numeric: true },
  { key: "status", label: "Status" },
  { key: "updated", label: "Updated" },
];

export default async function InventoriesPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const scope = readParam(params, "scope");
  const status = readParam(params, "status");
  const period = readParam(params, "period");

  const data = queryInventories({ q, scope, status, period });

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">GHG PROTOCOL LEDGER · 2026-Q4</span>
          <h1>Emissions inventories</h1>
          <p className="verdo-lede">
            Facility-level Scope 1, Scope 2, and Scope 3 emissions inventories reconciled against utility meters, fuel logs, and supplier disclosures.
          </p>
        </div>
        <div className="verdo-head-meta">
          <EvidenceLink evidenceId="EV-101" context="filtered inventory total" showId>
            {formatTonnes(data.totalTonnes)}
          </EvidenceLink>
        </div>
      </header>

      <VerdoFilterBar
        searchPlaceholder="Search facility, region, methodology, or owner"
        currentQuery={q}
        selects={[
          {
            param: "scope",
            label: "Scope",
            current: scope,
            options: data.scopes.map((s) => ({ value: s, label: s })),
          },
          {
            param: "period",
            label: "Period",
            current: period,
            options: data.periods.map((p) => ({ value: p, label: p })),
          },
        ]}
        pills={{
          param: "status",
          label: "Verification status",
          current: status,
          options: data.statuses.map((s) => ({ value: s, label: formatStatusLabel(s) })),
        }}
        resultCount={data.rows.length}
        totalCount={data.totalCount}
        entityLabel="inventories"
      />

      {data.rows.length === 0 ? (
        <VerdoEmptyState
          title="No emissions inventories match these filters"
          description="Adjust the scope, verification status, or search text to view tracked facility inventories."
          resetHref="/inventories"
        />
      ) : (
        <VerdoTable caption="Emissions inventories ledger" columns={COLUMNS}>
          {data.rows.map((row) => (
            <tr key={row.id}>
              <td>
                <div className="cell-name">{row.facility}</div>
                <div className="cell-sub">
                  {row.id} · {row.region} · {row.owner}
                </div>
              </td>
              <td>
                <StatusTag tone="quiet">{row.scope}</StatusTag>
              </td>
              <td>
                <div>{row.category}</div>
                <div className="cell-sub">{row.methodology}</div>
              </td>
              <td className="num">
                <EvidenceLink
                  evidenceId={row.evidenceId}
                  context={`${row.facility} current emissions`}
                >
                  {formatTonnes(row.tonnesCo2e)}
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink
                  evidenceId={row.evidenceId}
                  context={`${row.facility} prior period emissions`}
                >
                  {formatTonnes(row.priorTonnesCo2e)}
                </EvidenceLink>
              </td>
              <td>
                <StatusTag status={row.status} />
              </td>
              <td className="mono">{row.updatedAt}</td>
            </tr>
          ))}
        </VerdoTable>
      )}
    </div>
  );
}
