"use client";

import { useMemo } from "react";
import DataTableContainer from "@/components/DataTableContainer";
import { EvidenceLink, EvidenceProvider } from "@/components/Evidence";
import FilterPillGroup from "@/components/FilterPillGroup";
import { formatLabel } from "@/lib/brief";
import { resetLedger, useLedger, type LedgerEntityType } from "@/lib/data";
import { useUrlFilters } from "@/lib/useUrlFilters";

const AUDIT_FILTER_DEFAULTS = {
  action: "all",
  entity: "all",
  entry: "",
  q: "",
};

const ENTITY_TYPES: LedgerEntityType[] = [
  "retirement",
  "order",
  "credit_batch",
  "mrv_round",
  "emissions",
  "action",
];

export default function VerdoAuditLog() {
  const ledger = useLedger();
  const { filters, setFilter, toggleFilter, resetFilters, hasActiveFilters } =
    useUrlFilters(AUDIT_FILTER_DEFAULTS);

  const actionCounts = useMemo(() => {
    let approve = 0;
    let reject = 0;
    for (const entry of ledger.auditLog) {
      if (entry.action === "approve") approve += 1;
      if (entry.action === "reject") reject += 1;
    }
    return { approve, reject };
  }, [ledger.auditLog]);

  const filteredEntries = useMemo(() => {
    const query = filters.q.trim().toLowerCase();
    return ledger.auditLog.filter((entry) => {
      if (filters.action !== "all" && entry.action !== filters.action) return false;
      if (filters.entity !== "all" && entry.entityType !== filters.entity) return false;
      if (query) {
        const hay = `${entry.id} ${entry.actor} ${entry.entityId} ${entry.entityType} ${entry.summary} ${entry.evidenceIds.join(" ")}`.toLowerCase();
        if (!hay.includes(query)) return false;
      }
      return true;
    });
  }, [filters, ledger.auditLog]);

  return (
    <EvidenceProvider>
      <div className="stack-lg">
        <header className="page-head">
          <div>
            <span className="eyebrow">Verdo Governance · Immutable Audit Trail</span>
            <h1>
              Audit log <span className="hl mono">{ledger.auditLog.length}</span>
            </h1>
            <p className="lede">
              Append-only chronological record of every approval and rejection recorded in the
              synthetic ledger. Entries cannot be edited or deleted through the interface.
            </p>
          </div>
          <div className="head-controls">
            <FilterPillGroup
              label="Verdo views"
              items={[
                { id: "desk", label: "Carbon Desk", href: "/verdo", pressed: false },
                {
                  id: "audit",
                  label: "Audit Log",
                  href: "/verdo/audit",
                  count: ledger.auditLog.length,
                  pressed: true,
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

        <section className="panel" aria-labelledby="audit-table-h">
          <div className="panel-head">
            <h2 id="audit-table-h">Chronological audit entries</h2>
            <span className="count">
              {filteredEntries.length} of {ledger.auditLog.length}
            </span>
          </div>

          <div className="verdo-filter-stack">
            <div className="filter-bar">
              <FilterPillGroup
                label="Filter by audit action"
                items={[
                  {
                    id: "all",
                    label: "All actions",
                    count: ledger.auditLog.length,
                    pressed: filters.action === "all",
                    onToggle: () => setFilter("action", "all"),
                  },
                  {
                    id: "approve",
                    label: "Approved",
                    count: actionCounts.approve,
                    pressed: filters.action === "approve",
                    onToggle: () => toggleFilter("action", "approve"),
                  },
                  {
                    id: "reject",
                    label: "Rejected",
                    count: actionCounts.reject,
                    pressed: filters.action === "reject",
                    onToggle: () => toggleFilter("action", "reject"),
                  },
                ]}
              />

              <div className="verdo-filter-controls">
                <label htmlFor="audit-entity-select" className="sr-only">
                  Filter by entity type
                </label>
                <select
                  id="audit-entity-select"
                  className="team-select"
                  value={filters.entity}
                  onChange={(e) => setFilter("entity", e.target.value)}
                  aria-label="Filter by entity type"
                >
                  <option value="all">All entity types</option>
                  {ENTITY_TYPES.map((t) => (
                    <option key={t} value={t}>
                      {formatLabel(t)}
                    </option>
                  ))}
                </select>

                <input
                  type="search"
                  className="filter-search"
                  value={filters.q}
                  onChange={(e) => setFilter("q", e.target.value)}
                  placeholder="Search audit ID, actor, entity"
                  aria-label="Search audit log"
                />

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

          {filteredEntries.length === 0 ? (
            <div className="empty-box">No audit entries match the active filters.</div>
          ) : (
            <DataTableContainer
              labelledBy="audit-table-h"
              columns={[
                { label: "Audit ID" },
                { label: "Timestamp (UTC)" },
                { label: "Actor" },
                { label: "Entity" },
                { label: "Transition" },
                { label: "Evidence" },
              ]}
            >
              {filteredEntries.map((entry) => {
                const isHighlighted = filters.entry === entry.id;
                return (
                  <tr
                    key={entry.id}
                    id={entry.id}
                    className={isHighlighted ? "audit-row-highlight" : undefined}
                  >
                    <td className="mono">
                      <strong>{entry.id}</strong>
                      {isHighlighted ? <span className="hl" style={{ marginLeft: 6 }}>NEW</span> : null}
                    </td>
                    <td className="mono">{entry.timestamp}</td>
                    <td>
                      <div className="cell-name">{entry.actor}</div>
                      <div className="cell-sub">{entry.summary}</div>
                    </td>
                    <td>
                      <div className="mono">{entry.entityId}</div>
                      <div className="cell-sub">{formatLabel(entry.entityType)}</div>
                    </td>
                    <td className="mono">
                      <span className="ledger-status" data-status={entry.beforeStatus}>
                        {formatLabel(entry.beforeStatus)}
                      </span>{" "}
                      →{" "}
                      <span className="ledger-status" data-status={entry.afterStatus}>
                        {formatLabel(entry.afterStatus)}
                      </span>
                    </td>
                    <td>
                      <div className="filter-pills">
                        {entry.evidenceIds.map((evId) => (
                          <EvidenceLink key={evId} evidenceId={evId} variant="pill">
                            {evId}
                          </EvidenceLink>
                        ))}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </DataTableContainer>
          )}
        </section>
      </div>
    </EvidenceProvider>
  );
}
