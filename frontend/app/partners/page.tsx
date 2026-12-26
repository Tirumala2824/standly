import type { Metadata } from "next";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import { VerdoEmptyState } from "@/components/verdo/StateViews";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoFilterBar from "@/components/verdo/VerdoFilterBar";
import VerdoTable, { type VerdoColumn } from "@/components/verdo/VerdoTable";
import { formatTonnes, queryPartners, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Partner Accounts",
};

const COLUMNS: VerdoColumn[] = [
  { key: "name", label: "Counterparty" },
  { key: "type", label: "Role" },
  { key: "registry", label: "Registry account" },
  { key: "contracts", label: "Contracts", numeric: true },
  { key: "tonnes", label: "Contracted tCO2e", numeric: true },
  { key: "kyc", label: "KYC valid until" },
  { key: "status", label: "Status" },
];

export default async function PartnersPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const type = readParam(params, "type");
  const status = readParam(params, "status");

  const data = queryPartners({ q, type, status });

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">COUNTERPARTY & REGISTRY DIRECTORY</span>
          <h1>Partner accounts</h1>
          <p className="verdo-lede">
            Corporate buyers, carbon project developers, and accredited validation/verification bodies with registry sub-account mappings and KYC status.
          </p>
        </div>
        <div className="verdo-head-meta">
          <EvidenceLink evidenceId="EV-121" context="total partner contracted volume" showId>
            {formatTonnes(data.totalContractedTonnes)}
          </EvidenceLink>
        </div>
      </header>

      <VerdoFilterBar
        searchPlaceholder="Search partner name, region, registry account, or desk lead"
        currentQuery={q}
        selects={[
          {
            param: "type",
            label: "Partner type",
            current: type,
            options: data.types.map((t) => ({ value: t, label: formatStatusLabel(t) })),
          },
        ]}
        pills={{
          param: "status",
          label: "Account status",
          current: status,
          options: data.statuses.map((s) => ({ value: s, label: formatStatusLabel(s) })),
        }}
        resultCount={data.rows.length}
        totalCount={data.totalCount}
        entityLabel="partner accounts"
      />

      {data.rows.length === 0 ? (
        <VerdoEmptyState
          title="No partner accounts match these filters"
          description="Clear the partner type or status filter to inspect all desk counterparties."
          resetHref="/partners"
        />
      ) : (
        <VerdoTable caption="Partner accounts directory" columns={COLUMNS}>
          {data.rows.map((row) => (
            <tr key={row.id}>
              <td>
                <div className="cell-name">{row.name}</div>
                <div className="cell-sub">
                  {row.id} · {row.region} · Lead {row.deskLead}
                </div>
              </td>
              <td>
                <StatusTag tone="quiet">{formatStatusLabel(row.type)}</StatusTag>
              </td>
              <td className="mono">{row.registryAccount}</td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.name} active contracts`}>
                  {row.activeContracts}
                </EvidenceLink>
              </td>
              <td className="num">
                <EvidenceLink evidenceId={row.evidenceId} context={`${row.name} contracted tonnes`}>
                  {formatTonnes(row.contractedTonnes)}
                </EvidenceLink>
              </td>
              <td className="mono">{row.kycValidUntil}</td>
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
