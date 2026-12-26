"use client";

import Link from "next/link";
import { useMemo } from "react";
import ActionQueue from "@/components/ActionQueue";
import DataTableContainer from "@/components/DataTableContainer";
import { EvidenceLink, EvidenceProvider } from "@/components/Evidence";
import FilterPillGroup from "@/components/FilterPillGroup";
import { formatLabel } from "@/lib/brief";
import {
  getLedgerStorageError,
  resetLedger,
  useLedger,
  type CreditBatchStatus,
  type RegistryStandard,
} from "@/lib/data";
import { useUrlFilters } from "@/lib/useUrlFilters";

const DESK_FILTER_DEFAULTS = {
  registry: "all",
  vintage: "all",
  status: "all",
  q: "",
};

const REGISTRIES: RegistryStandard[] = ["Verra VCS", "Gold Standard", "Puro.earth"];
const VINTAGES = ["2023", "2024", "2025"];
const STATUSES: CreditBatchStatus[] = ["available", "allocated", "under_mrv", "retired"];

export default function VerdoDesk() {
  const ledger = useLedger();
  const storageError = getLedgerStorageError();
  const { filters, setFilter, setFilters, toggleFilter, resetFilters, hasActiveFilters } =
    useUrlFilters(DESK_FILTER_DEFAULTS);

  const registryCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const batch of ledger.batches) {
      counts.set(batch.registry, (counts.get(batch.registry) ?? 0) + 1);
    }
    return counts;
  }, [ledger.batches]);

  const vintageCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const batch of ledger.batches) {
      counts.set(batch.vintage, (counts.get(batch.vintage) ?? 0) + 1);
    }
    return counts;
  }, [ledger.batches]);

  const filteredBatches = useMemo(() => {
    const query = filters.q.trim().toLowerCase();
    return ledger.batches.filter((batch) => {
      if (filters.registry !== "all" && batch.registry !== filters.registry) return false;
      if (filters.vintage !== "all" && batch.vintage !== filters.vintage) return false;
      if (filters.status !== "all" && batch.status !== filters.status) return false;
      if (query) {
        const hay = `${batch.id} ${batch.projectName} ${batch.registry} ${batch.vintage} ${batch.region} ${batch.methodology} ${batch.serialRange}`.toLowerCase();
        if (!hay.includes(query)) return false;
      }
      return true;
    });
  }, [filters, ledger.batches]);

  const pendingApprovals = useMemo(
    () => ledger.approvals.filter((a) => a.status === "proposed"),
    [ledger.approvals],
  );
  const decidedApprovals = useMemo(
    () => ledger.approvals.filter((a) => a.status !== "proposed"),
    [ledger.approvals],
  );

  return (
    <EvidenceProvider>
      <div className="stack-lg">
        <header className="page-head">
          <div>
            <span className="eyebrow">Verdo Carbon Desk · Synthetic Local Ledger</span>
            <h1>
              Governance, <span className="hl">evidence</span> &amp; approvals
            </h1>
            <p className="lede">
              Every emissions, credit batch, order, retirement, and MRV figure links directly to its
              source evidence record. Filters sync to the URL for sharing, and approvals append
              immutable entries to the local audit log.
            </p>
          </div>
          <div className="head-controls">
            <FilterPillGroup
              label="Verdo views"
              items={[
                { id: "desk", label: "Carbon Desk", href: "/verdo", pressed: true },
                {
                  id: "audit",
                  label: "Audit Log",
                  href: "/verdo/audit",
                  count: ledger.auditLog.length,
                  pressed: false,
                },
              ]}
            />
            <button
              type="button"
              className="btn-ghost btn-sm"
              onClick={() => resetLedger()}
            >
              Reset ledger
            </button>
          </div>
        </header>

        {storageError && (
          <div className="msg err" role="alert">
            {storageError}
          </div>
        )}

        <section className="kpi-strip verdo-kpi-strip" aria-label="Carbon desk key figures">
          {ledger.kpis.map((kpi) => (
            <div className="kpi" key={kpi.id} data-tone={kpi.tone}>
              <span className="kpi-label">{kpi.label}</span>
              <EvidenceLink
                evidenceId={kpi.evidenceId}
                variant="kpi"
                ariaLabel={`Inspect source evidence for ${kpi.label}: ${kpi.value} ${kpi.unit}`}
              >
                <span className="kpi-value">
                  {kpi.value}
                  <small> {kpi.unit}</small>
                </span>
                <span className="evidence-kpi-tag mono">{kpi.evidenceId}</span>
              </EvidenceLink>
              <span className="kpi-note">{kpi.note}</span>
            </div>
          ))}
        </section>

        <div className="dash-grid">
          <div className="dash-col">
            <section className="panel" aria-labelledby="batches-h">
              <div className="panel-head">
                <h2 id="batches-h">Credit batches</h2>
                <span className="count">
                  {filteredBatches.length} of {ledger.batches.length}
                </span>
              </div>
              <p className="panel-sub">
                Filter by registry standard, vintage year, status, or search text. Copy the URL to
                share this exact filtered view.
              </p>

              <div className="verdo-filter-stack">
                <div className="filter-bar">
                  <FilterPillGroup
                    label="Filter by registry standard"
                    items={[
                      {
                        id: "all",
                        label: "All registries",
                        count: ledger.batches.length,
                        pressed: filters.registry === "all",
                        onToggle: () => setFilter("registry", "all"),
                      },
                      ...REGISTRIES.map((reg) => ({
                        id: reg,
                        label: reg,
                        count: registryCounts.get(reg) ?? 0,
                        pressed: filters.registry === reg,
                        onToggle: () => toggleFilter("registry", reg),
                      })),
                    ]}
                  />
                  <input
                    type="search"
                    className="filter-search"
                    value={filters.q}
                    onChange={(e) => setFilter("q", e.target.value)}
                    placeholder="Search project, serial, region"
                    aria-label="Search credit batches"
                  />
                </div>

                <div className="filter-bar verdo-filter-bar-secondary">
                  <FilterPillGroup
                    label="Filter by vintage year"
                    items={[
                      {
                        id: "all",
                        label: "All vintages",
                        pressed: filters.vintage === "all",
                        onToggle: () => setFilter("vintage", "all"),
                      },
                      ...VINTAGES.map((year) => ({
                        id: year,
                        label: year,
                        count: vintageCounts.get(year) ?? 0,
                        pressed: filters.vintage === year,
                        onToggle: () => toggleFilter("vintage", year),
                      })),
                    ]}
                  />

                  <div className="verdo-filter-controls">
                    <label htmlFor="batch-status-select" className="sr-only">
                      Filter by batch status
                    </label>
                    <select
                      id="batch-status-select"
                      className="team-select"
                      value={filters.status}
                      onChange={(e) => setFilter("status", e.target.value)}
                      aria-label="Filter by batch status"
                    >
                      <option value="all">All statuses</option>
                      {STATUSES.map((st) => (
                        <option key={st} value={st}>
                          {formatLabel(st)}
                        </option>
                      ))}
                    </select>

                    {hasActiveFilters && (
                      <button
                        type="button"
                        className="btn-ghost btn-sm"
                        onClick={() => resetFilters()}
                      >
                        Reset filters
                      </button>
                    )}
                  </div>
                </div>
              </div>

              {filteredBatches.length === 0 ? (
                <div className="empty-box">
                  No credit batches match the active URL filters.{" "}
                  <button
                    type="button"
                    className="evidence-inline-trigger"
                    onClick={() => setFilters(DESK_FILTER_DEFAULTS)}
                  >
                    Clear all filters
                  </button>
                </div>
              ) : (
                <DataTableContainer
                  labelledBy="batches-h"
                  columns={[
                    { label: "Project & serial" },
                    { label: "Registry" },
                    { label: "Vintage", className: "num" },
                    { label: "Available", className: "num" },
                    { label: "Status" },
                    { label: "Evidence" },
                  ]}
                >
                  {filteredBatches.map((batch) => (
                    <tr key={batch.id}>
                      <td>
                        <div className="cell-name">{batch.projectName}</div>
                        <div className="cell-sub mono">{batch.serialRange}</div>
                      </td>
                      <td>{batch.registry}</td>
                      <td className="mono num">{batch.vintage}</td>
                      <td className="mono num">
                        <EvidenceLink
                          evidenceId={batch.evidenceId}
                          ariaLabel={`Inspect evidence for ${batch.projectName} volume`}
                        >
                          {batch.availableTco2e.toLocaleString("en-US")} tCO2e
                        </EvidenceLink>
                      </td>
                      <td>
                        <span className="ledger-status" data-status={batch.status}>
                          {formatLabel(batch.status)}
                        </span>
                      </td>
                      <td>
                        <EvidenceLink evidenceId={batch.evidenceId} variant="pill">
                          {batch.evidenceId}
                        </EvidenceLink>
                      </td>
                    </tr>
                  ))}
                </DataTableContainer>
              )}
            </section>
          </div>

          <div className="dash-col">
            <section className="panel" aria-labelledby="verdo-approvals-h">
              <div className="panel-head">
                <h2 id="verdo-approvals-h">Approval queue</h2>
                <span className="count">{pendingApprovals.length} pending</span>
              </div>
              <p className="panel-sub">
                Review linked emissions and batch evidence before deciding. Every decision appends an
                immutable audit record.
              </p>
              <ActionQueue mode="ledger" approvals={pendingApprovals} canDecide />
            </section>

            {decidedApprovals.length > 0 && (
              <section className="panel" aria-labelledby="verdo-decided-h">
                <div className="panel-head">
                  <h2 id="verdo-decided-h">Decided this session</h2>
                  <Link href="/verdo/audit" className="count">
                    View audit log ({ledger.auditLog.length}) →
                  </Link>
                </div>
                <ActionQueue mode="ledger" approvals={decidedApprovals} canDecide={false} />
              </section>
            )}
          </div>
        </div>
      </div>
    </EvidenceProvider>
  );
}
