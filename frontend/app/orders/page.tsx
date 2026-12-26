import type { Metadata } from "next";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import { VerdoEmptyState } from "@/components/verdo/StateViews";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoFilterBar from "@/components/verdo/VerdoFilterBar";
import VerdoTable, { type VerdoColumn } from "@/components/verdo/VerdoTable";
import { formatTonnes, formatUsd, queryOrders, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "B2B Orders",
};

const COLUMNS: VerdoColumn[] = [
  { key: "id", label: "Order & buyer" },
  { key: "batch", label: "Batch & registry" },
  { key: "tonnes", label: "Volume", numeric: true },
  { key: "price", label: "Unit price", numeric: true },
  { key: "total", label: "Total value", numeric: true },
  { key: "delivery", label: "Delivery" },
  { key: "status", label: "Status" },
];

export default async function OrdersPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const status = readParam(params, "status");
  const registry = readParam(params, "registry");

  const data = queryOrders({ q, status, registry });

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">B2B OFFTAKE & ALLOCATION BOOK</span>
          <h1>B2B orders</h1>
          <p className="verdo-lede">
            Corporate buyer purchase orders, registry allocations, and delivery-vs-payment settlement status.
          </p>
        </div>
        <div className="verdo-head-meta">
          <EvidenceLink evidenceId="EV-111" context="filtered B2B order volume" showId>
            {formatUsd(data.totalUsd)} ({formatTonnes(data.totalTonnes)})
          </EvidenceLink>
        </div>
      </header>

      <VerdoFilterBar
        searchPlaceholder="Search order ID, buyer, batch, or desk owner"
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
          label: "Order status",
          current: status,
          options: data.statuses.map((s) => ({ value: s, label: formatStatusLabel(s) })),
        }}
        resultCount={data.rows.length}
        totalCount={data.totalCount}
        entityLabel="B2B orders"
      />

      {data.rows.length === 0 ? (
        <VerdoEmptyState
          title="No B2B orders match these filters"
          description="Clear the registry or status filter to view all corporate buyer orders."
          resetHref="/orders"
        />
      ) : (
        <VerdoTable caption="B2B carbon credit orders" columns={COLUMNS}>
          {data.rows.map((row) => (
            <tr key={row.id}>
              <td>
                <div className="cell-name">{row.partnerName}</div>
                <div className="cell-sub">
                  {row.id} · Owner {row.deskOwner} · {row.createdAt}
                </div>
              </td>
              <td>
                <div className="mono">{row.batchId}</div>
                <div className="cell-sub">{row.registry}</div>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} contracted tonnes`}>
                  {formatTonnes(row.tonnes)}
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} unit price`}>
                  {formatUsd(row.unitPriceUsd)}
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.id} total contract value`}>
                  {formatUsd(row.totalUsd)}
                </EvidenceLink>
              </td>
              <td className="mono">{row.deliveryQuarter}</td>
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
