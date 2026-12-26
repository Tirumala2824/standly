import type { Metadata } from "next";
import Link from "next/link";
import {
  getLedgerOverview,
  getLocalDeskPersona,
  getSourceEvidenceById,
  listApprovals,
  listAuditLog,
  listB2BOrders,
  listCreditBatches,
  listEmissionsInventories,
  listLocalDeskPersonas,
  listMrvRounds,
  listPartnerAccounts,
  listRetirements,
  listSourceEvidence,
  readSearchParam,
  type VerdoSearchParams,
} from "@/lib/data";
import { resetVerdoLedgerAction, submitApprovalDecisionAction } from "./actions";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Verdo Carbon Desk | Offline Synthetic Ledger",
};

type Props = {
  searchParams: Promise<VerdoSearchParams>;
};

function formatNumber(value: number): string {
  return new Intl.NumberFormat("en-US").format(value);
}

function formatUsd(value: number): string {
  return new Intl.NumberFormat("en-US", {
    style: "currency",
    currency: "USD",
    maximumFractionDigits: 0,
  }).format(value);
}

export default async function VerdoDeskPage({ searchParams }: Props) {
  const sp = await searchParams;
  const q = readSearchParam(sp, "q") ?? "";
  const scope = readSearchParam(sp, "scope") ?? "";
  const status = readSearchParam(sp, "status") ?? "";
  const personaParam = readSearchParam(sp, "persona");
  const simulate = readSearchParam(sp, "simulate") ?? "";
  const selectedEvidenceId = readSearchParam(sp, "evidence") ?? "";

  const persona = getLocalDeskPersona(personaParam);
  const personas = listLocalDeskPersonas();

  const [
    overview,
    inventories,
    batches,
    orders,
    retirements,
    mrvRounds,
    partners,
    approvals,
    evidenceList,
    auditLog,
    selectedEvidence,
  ] = await Promise.all([
    getLedgerOverview(sp),
    listEmissionsInventories(sp),
    listCreditBatches({ q, simulate }),
    listB2BOrders({ q, simulate }),
    listRetirements({ q, simulate }),
    listMrvRounds({ q, simulate }),
    listPartnerAccounts({ q, simulate }),
    listApprovals(sp),
    listSourceEvidence({ q, simulate }),
    listAuditLog({ q, simulate }),
    selectedEvidenceId ? getSourceEvidenceById(selectedEvidenceId, sp) : Promise.resolve(null),
  ]);

  const partnerNameById = new Map(partners.items.map((p) => [p.id, p.name]));
  const batchNameById = new Map(batches.items.map((b) => [b.id, b.projectName]));
  const m = overview.metrics;

  const canDecide = persona.permissions.includes("approvals:decide");

  return (
    <div style={{ paddingTop: 20, paddingBottom: 48 }}>
      <header className="page-head" style={{ alignItems: "flex-start" }}>
        <div>
          <span className="eyebrow">
            Verdo Offline Carbon Desk · {overview.seedVersion} · as of {overview.asOf}
          </span>
          <h1>Synthetic Carbon Ledger</h1>
          <p className="lede">
            Running 100% offline behind <code>lib/data.ts</code> with traceable source-evidence links on every
            figure and a strictly append-only audit log.
          </p>
        </div>
        <div
          className="panel"
          style={{ minWidth: 280, padding: "12px 16px", margin: 0 }}
          aria-label="Active local desk persona"
        >
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
            <strong>{persona.name}</strong>
            <span className="source-badge" data-source="simulated">
              {persona.roleLabel}
            </span>
          </div>
          <div className="panel-sub" style={{ margin: "4px 0 8px" }}>
            {persona.title} · {persona.desk}
          </div>
          <div style={{ display: "flex", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
            {personas.map((p) => (
              <Link
                key={p.id}
                href={`/verdo?persona=${encodeURIComponent(p.id)}${q ? `&q=${encodeURIComponent(q)}` : ""}`}
                className={p.id === persona.id ? "btn-primary btn-sm" : "btn-ghost btn-sm"}
              >
                {p.roleLabel}
              </Link>
            ))}
            <form action={resetVerdoLedgerAction}>
              <button type="submit" className="btn-ghost btn-sm">
                Reset ledger
              </button>
            </form>
          </div>
        </div>
      </header>

      <section className="panel" style={{ marginBottom: 20 }} aria-label="Ledger filters and simulation">
        <form method="get" action="/verdo" style={{ display: "flex", flexWrap: "wrap", gap: 10, alignItems: "center" }}>
          <input type="hidden" name="persona" value={persona.id} />
          <label className="sr-only" htmlFor="verdo-q">
            Search ledger
          </label>
          <input
            id="verdo-q"
            name="q"
            type="search"
            defaultValue={q}
            placeholder="Search facilities, batches, orders, audit..."
            style={{ padding: "6px 10px", minWidth: 260 }}
          />
          <label className="sr-only" htmlFor="verdo-scope">
            Emissions scope
          </label>
          <select id="verdo-scope" name="scope" defaultValue={scope} className="team-select">
            <option value="">All scopes</option>
            <option value="scope_1">Scope 1</option>
            <option value="scope_2">Scope 2</option>
            <option value="scope_3">Scope 3</option>
          </select>
          <label className="sr-only" htmlFor="verdo-status">
            Approval status
          </label>
          <select id="verdo-status" name="status" defaultValue={status} className="team-select">
            <option value="">All approval states</option>
            <option value="pending">Pending</option>
            <option value="approved">Approved</option>
            <option value="rejected">Rejected</option>
          </select>
          <button type="submit" className="btn-primary btn-sm">
            Apply filters
          </button>
          <Link href={`/verdo?persona=${encodeURIComponent(persona.id)}`} className="btn-ghost btn-sm">
            Clear
          </Link>
          <span style={{ marginLeft: "auto", display: "flex", gap: 6, alignItems: "center" }}>
            <span className="panel-sub" style={{ margin: 0 }}>
              Simulate:
            </span>
            <Link
              href={`/verdo?persona=${encodeURIComponent(persona.id)}&simulate=empty`}
              className="btn-ghost btn-sm"
            >
              Empty
            </Link>
            <Link
              href={`/verdo?persona=${encodeURIComponent(persona.id)}&simulate=error`}
              className="btn-ghost btn-sm"
            >
              Error
            </Link>
          </span>
        </form>
      </section>

      <section className="kpi-strip" aria-label="Evidence-backed carbon metrics">
        <div className="kpi">
          <span className="kpi-label">Reported emissions</span>
          <span className="kpi-value">
            {formatNumber(m.totalEmissionsTonnes.value)}
            <small> {m.totalEmissionsTonnes.unit}</small>
          </span>
          <span className="kpi-note">
            Evidence:{" "}
            {m.totalEmissionsTonnes.evidenceIds.slice(0, 2).map((id, idx) => (
              <span key={id}>
                {idx > 0 ? ", " : ""}
                <Link href={`/verdo?persona=${encodeURIComponent(persona.id)}&evidence=${encodeURIComponent(id)}`}>
                  {id}
                </Link>
              </span>
            ))}
          </span>
        </div>
        <div className="kpi">
          <span className="kpi-label">Available credits</span>
          <span className="kpi-value">
            {formatNumber(m.availableCreditTonnes.value)}
            <small> {m.availableCreditTonnes.unit}</small>
          </span>
          <span className="kpi-note">
            Evidence:{" "}
            <Link
              href={`/verdo?persona=${encodeURIComponent(persona.id)}&evidence=${encodeURIComponent(m.availableCreditTonnes.evidenceIds[0])}`}
            >
              {m.availableCreditTonnes.evidenceIds[0]}
            </Link>
          </span>
        </div>
        <div className="kpi">
          <span className="kpi-label">Retired credits</span>
          <span className="kpi-value">
            {formatNumber(m.retiredCreditTonnes.value)}
            <small> {m.retiredCreditTonnes.unit}</small>
          </span>
          <span className="kpi-note">
            Evidence:{" "}
            <Link
              href={`/verdo?persona=${encodeURIComponent(persona.id)}&evidence=${encodeURIComponent(m.retiredCreditTonnes.evidenceIds[0])}`}
            >
              {m.retiredCreditTonnes.evidenceIds[0]}
            </Link>
          </span>
        </div>
        <div className="kpi" data-tone={m.pendingApprovalsCount.value > 0 ? "neg" : undefined}>
          <span className="kpi-label">Pending approvals</span>
          <span className="kpi-value">{m.pendingApprovalsCount.value}</span>
          <span className="kpi-note">
            Open B2B value: {formatUsd(m.openOrderValueUsd.value)}
          </span>
        </div>
        <div className="kpi">
          <span className="kpi-label">Verified MRV volume</span>
          <span className="kpi-value">
            {formatNumber(m.verifiedMrvTonnes.value)}
            <small> tCO2e</small>
          </span>
          <span className="kpi-note">
            Evidence:{" "}
            <Link
              href={`/verdo?persona=${encodeURIComponent(persona.id)}&evidence=${encodeURIComponent(m.verifiedMrvTonnes.evidenceIds[0])}`}
            >
              {m.verifiedMrvTonnes.evidenceIds[0]}
            </Link>
          </span>
        </div>
        <div className="kpi">
          <span className="kpi-label">Immutable audit log</span>
          <span className="kpi-value">{m.auditEntryCount.value}</span>
          <span className="kpi-note">append-only compliance entries</span>
        </div>
      </section>

      {selectedEvidence ? (
        <section className="panel" style={{ marginTop: 20 }} aria-labelledby="ev-inspector-h">
          <div className="panel-head">
            <h2 id="ev-inspector-h">Source Evidence: {selectedEvidence.id}</h2>
            <Link href={`/verdo?persona=${encodeURIComponent(persona.id)}`} className="btn-ghost btn-sm">
              Close
            </Link>
          </div>
          <p style={{ margin: "6px 0" }}>
            <strong>{selectedEvidence.title}</strong> ({selectedEvidence.referenceCode})
          </p>
          <p className="panel-sub" style={{ margin: "4px 0" }}>
            System: {selectedEvidence.sourceSystem} · Verified by {selectedEvidence.verifiedBy} · Captured{" "}
            {selectedEvidence.capturedAt} · Checksum <code>{selectedEvidence.checksum}</code>
          </p>
          <p style={{ margin: "8px 0 0" }}>{selectedEvidence.summary}</p>
        </section>
      ) : null}

      <div className="dash-grid" style={{ marginTop: 24 }}>
        <div className="dash-col">
          <section className="panel" aria-labelledby="verdo-approvals-h">
            <div className="panel-head">
              <h2 id="verdo-approvals-h">Approval Queue</h2>
              <span className="count">{approvals.total}</span>
            </div>
            <p className="panel-sub">
              Every decision validates the state transition in server memory and appends an immutable audit log entry.
            </p>
            {approvals.isEmpty ? (
              <div className="empty-box">No approval requests match the current filter.</div>
            ) : (
              <ul className="side-list">
                {approvals.items.map((apr) => (
                  <li key={apr.id} style={{ paddingBottom: 12 }}>
                    <div className="side-row" style={{ alignItems: "flex-start", gap: 12 }}>
                      <div>
                        <span className="side-title">{apr.title}</span>
                        <span className="side-sub">
                          {apr.targetType} · {formatNumber(apr.impactTonnes)} tCO2e
                          {apr.impactUsd !== null ? ` · ${formatUsd(apr.impactUsd)}` : ""} · status:{" "}
                          <strong>{apr.status}</strong>
                        </span>
                        <p className="explain" style={{ margin: "4px 0" }}>
                          {apr.summary}
                        </p>
                        <span className="side-sub">
                          Evidence:{" "}
                          {apr.evidenceIds.map((evId, idx) => (
                            <span key={evId}>
                              {idx > 0 ? ", " : ""}
                              <Link
                                href={`/verdo?persona=${encodeURIComponent(persona.id)}&evidence=${encodeURIComponent(evId)}`}
                              >
                                {evId}
                              </Link>
                            </span>
                          ))}
                        </span>
                        {apr.decidedBy ? (
                          <div className="side-sub">
                            Decided by {apr.decidedBy} at {apr.decidedAt}
                          </div>
                        ) : null}
                      </div>
                      {apr.status === "pending" && canDecide ? (
                        <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
                          <form action={submitApprovalDecisionAction}>
                            <input type="hidden" name="approvalId" value={apr.id} />
                            <input type="hidden" name="decision" value="approved" />
                            <input type="hidden" name="actorId" value={persona.id} />
                            <button type="submit" className="btn-primary btn-sm">
                              Approve
                            </button>
                          </form>
                          <form action={submitApprovalDecisionAction}>
                            <input type="hidden" name="approvalId" value={apr.id} />
                            <input type="hidden" name="decision" value="rejected" />
                            <input type="hidden" name="actorId" value={persona.id} />
                            <button type="submit" className="btn-ghost btn-sm">
                              Reject
                            </button>
                          </form>
                        </div>
                      ) : null}
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section className="panel" aria-labelledby="verdo-inv-h">
            <div className="panel-head">
              <h2 id="verdo-inv-h">Emissions Inventories</h2>
              <span className="count">{inventories.total}</span>
            </div>
            {inventories.isEmpty ? (
              <div className="empty-box">No emissions inventory records match the current filter.</div>
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>Period</th>
                      <th>Facility</th>
                      <th>Scope</th>
                      <th>tCO2e</th>
                      <th>Evidence</th>
                    </tr>
                  </thead>
                  <tbody>
                    {inventories.items.map((inv) => (
                      <tr key={inv.id}>
                        <td className="mono">{inv.reportingPeriod}</td>
                        <td>{inv.facility}</td>
                        <td className="mono">{inv.scope}</td>
                        <td className="mono">{formatNumber(inv.tonnesCo2e)}</td>
                        <td className="mono">
                          <Link
                            href={`/verdo?persona=${encodeURIComponent(persona.id)}&evidence=${encodeURIComponent(inv.evidenceIds[0])}`}
                          >
                            {inv.evidenceIds[0]}
                          </Link>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </div>

        <div className="dash-col">
          <section className="panel" aria-labelledby="verdo-batches-h">
            <div className="panel-head">
              <h2 id="verdo-batches-h">Credit Batches &amp; MRV Rounds</h2>
              <span className="count">{batches.total}</span>
            </div>
            {batches.isEmpty ? (
              <div className="empty-box">No credit batches match the current filter.</div>
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>Project</th>
                      <th>Registry</th>
                      <th>Available</th>
                      <th>Retired</th>
                      <th>Price</th>
                    </tr>
                  </thead>
                  <tbody>
                    {batches.items.map((batch) => (
                      <tr key={batch.id}>
                        <td>{batch.projectName}</td>
                        <td>{batch.registry}</td>
                        <td className="mono">{formatNumber(batch.availableTonnes)}</td>
                        <td className="mono">{formatNumber(batch.retiredTonnes)}</td>
                        <td className="mono">{formatUsd(batch.unitPriceUsd)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            <div style={{ marginTop: 12 }} className="panel-sub">
              MRV rounds tracked: {mrvRounds.total} · Partner accounts: {partners.total} · Evidence records:{" "}
              {evidenceList.total}
            </div>
          </section>

          <section className="panel" aria-labelledby="verdo-orders-h">
            <div className="panel-head">
              <h2 id="verdo-orders-h">B2B Orders &amp; Retirements</h2>
              <span className="count">{orders.total + retirements.total}</span>
            </div>
            {orders.isEmpty && retirements.isEmpty ? (
              <div className="empty-box">No B2B orders or retirements match the current filter.</div>
            ) : (
              <ul className="side-list">
                {orders.items.map((ord) => (
                  <li key={ord.id}>
                    <span className="side-title">
                      {ord.orderNumber} · {partnerNameById.get(ord.partnerId) ?? ord.partnerId}
                    </span>
                    <span className="side-sub">
                      {formatNumber(ord.tonnes)} tCO2e ({batchNameById.get(ord.batchId) ?? ord.batchId}) ·{" "}
                      {formatUsd(ord.totalUsd)} · <strong>{ord.status}</strong>
                    </span>
                  </li>
                ))}
                {retirements.items.map((ret) => (
                  <li key={ret.id}>
                    <span className="side-title">
                      {ret.certificateCode} · {ret.beneficiaryName}
                    </span>
                    <span className="side-sub">
                      {formatNumber(ret.tonnes)} tCO2e · {ret.claimPeriod} · <strong>{ret.status}</strong>
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      </div>

      <section className="panel" style={{ marginTop: 24 }} aria-labelledby="verdo-audit-h">
        <div className="panel-head">
          <h2 id="verdo-audit-h">Immutable Audit Log</h2>
          <span className="count">{auditLog.total}</span>
        </div>
        <p className="panel-sub">
          Strictly append-only compliance trail. No edit or delete operations are exposed in <code>lib/data.ts</code>.
        </p>
        {auditLog.isEmpty ? (
          <div className="empty-box">No audit log entries match the current filter.</div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>#</th>
                  <th>Timestamp</th>
                  <th>Actor</th>
                  <th>Action</th>
                  <th>Entity</th>
                  <th>Transition</th>
                  <th>Note</th>
                </tr>
              </thead>
              <tbody>
                {auditLog.items.map((entry) => (
                  <tr key={entry.id}>
                    <td className="mono">{entry.sequence}</td>
                    <td className="mono">{entry.timestamp}</td>
                    <td>
                      {entry.actorName} ({entry.actorRole})
                    </td>
                    <td className="mono">{entry.action}</td>
                    <td className="mono">{entry.entityId}</td>
                    <td className="mono">
                      {entry.previousState ?? "∅"} → {entry.nextState}
                    </td>
                    <td>{entry.note}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}
