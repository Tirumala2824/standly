import type { Metadata } from "next";
import Link from "next/link";
import EvidenceLink from "@/components/verdo/EvidenceLink";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import {
  formatNumber,
  formatTonnes,
  formatUsd,
  getOverviewSummary,
} from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Daily Overview | Verdo",
};

export default function OverviewPage() {
  const overview = getOverviewSummary();

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">VERDO CARBON DESK · {overview.deskDate}</span>
          <h1>Daily carbon desk overview</h1>
          <p className="verdo-lede">
            Portfolio emissions, verified credit inventory, active MRV rounds, open B2B orders, and pending approvals. Every figure links directly to its source evidence record.
          </p>
        </div>
        <div className="verdo-head-meta">
          <StatusTag tone="quiet">Seeded ledger</StatusTag>
          <Link href="/approvals" className="btn-ink btn-sm">
            Review approvals ({overview.pendingApprovals.length})
          </Link>
        </div>
      </header>

      <section aria-label="Desk key metrics">
        <div className="verdo-kpi-grid">
          {overview.metrics.map((metric) => (
            <article key={metric.id} className="verdo-kpi" data-tone={metric.tone}>
              <div className="verdo-kpi-top">
                <span className="verdo-kpi-label">{metric.label}</span>
                <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                  {metric.evidenceId}
                </span>
              </div>
              <div className="verdo-kpi-value">
                <EvidenceLink evidenceId={metric.evidenceId} context={metric.label}>
                  {metric.value}
                </EvidenceLink>
              </div>
              <div className="verdo-kpi-foot">
                <span>{metric.note}</span>
                <Link href={metric.href} className="verdo-panel-link">
                  Open
                </Link>
              </div>
            </article>
          ))}
        </div>
      </section>

      <div className="verdo-two-col">
        <div className="stack-lg">
          <section className="verdo-panel" aria-labelledby="overview-approvals-heading">
            <div className="verdo-panel-head">
              <h2 id="overview-approvals-heading">
                Pending approvals <span className="mono">({overview.pendingApprovals.length})</span>
              </h2>
              <Link href="/approvals" className="verdo-panel-link">
                Open queue
              </Link>
            </div>
            {overview.pendingApprovals.length === 0 ? (
              <p style={{ margin: 0, color: "var(--muted)" }}>
                All desk approvals are cleared.
              </p>
            ) : (
              <ul className="compact-list">
                {overview.pendingApprovals.map((item) => (
                  <li key={item.id}>
                    <div className="compact-main">
                      <span className="compact-title">{item.title}</span>
                      <span className="compact-sub">
                        {item.id} · {item.counterparty} · Due {item.dueBy}
                      </span>
                    </div>
                    <div className="compact-right">
                      <EvidenceLink
                        evidenceId={item.evidenceId}
                        context={`${item.id} volume`}
                      >
                        {formatTonnes(item.tonnes)}
                      </EvidenceLink>
                      <StatusTag status={item.riskLevel}>
                        {formatStatusLabel(item.riskLevel)} risk
                      </StatusTag>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section className="verdo-panel" aria-labelledby="overview-orders-heading">
            <div className="verdo-panel-head">
              <h2 id="overview-orders-heading">
                Open B2B orders <span className="mono">({overview.openOrders.length})</span>
              </h2>
              <Link href="/orders" className="verdo-panel-link">
                View all orders
              </Link>
            </div>
            <ul className="compact-list">
              {overview.openOrders.map((order) => (
                <li key={order.id}>
                  <div className="compact-main">
                    <span className="compact-title">
                      {order.partnerName} <span className="mono">({order.id})</span>
                    </span>
                    <span className="compact-sub">
                      {order.batchId} · {order.registry} · Delivery {order.deliveryQuarter}
                    </span>
                  </div>
                  <div className="compact-right">
                    <EvidenceLink
                      evidenceId={order.evidenceId}
                      context={`${order.id} value`}
                    >
                      {formatUsd(order.totalUsd)}
                    </EvidenceLink>
                    <StatusTag status={order.status} />
                  </div>
                </li>
              ))}
            </ul>
          </section>
        </div>

        <div className="stack-lg">
          <section className="verdo-panel" aria-labelledby="overview-mrv-heading">
            <div className="verdo-panel-head">
              <h2 id="overview-mrv-heading">
                Active MRV rounds <span className="mono">({overview.activeMrv.length})</span>
              </h2>
              <Link href="/mrv" className="verdo-panel-link">
                Inspect MRV
              </Link>
            </div>
            <ul className="compact-list">
              {overview.activeMrv.map((round) => (
                <li key={round.id}>
                  <div className="compact-main">
                    <span className="compact-title">{round.projectName}</span>
                    <span className="compact-sub">
                      {round.id} · {round.verifier} · Due {round.dueDate}
                    </span>
                  </div>
                  <div className="compact-right">
                    <EvidenceLink
                      evidenceId={round.evidenceId}
                      context={`${round.id} confidence`}
                    >
                      {formatNumber(round.confidencePct)}%
                    </EvidenceLink>
                    <StatusTag status={round.status} />
                  </div>
                </li>
              ))}
            </ul>
          </section>

          <section className="verdo-panel" aria-labelledby="overview-audit-heading">
            <div className="verdo-panel-head">
              <h2 id="overview-audit-heading">Recent audit trail</h2>
              <Link href="/audit" className="verdo-panel-link">
                Full audit log
              </Link>
            </div>
            <ul className="compact-list">
              {overview.recentAudit.map((entry) => (
                <li key={entry.id}>
                  <div className="compact-main">
                    <span className="compact-title">{entry.summary}</span>
                    <span className="compact-sub">
                      {entry.id} · {entry.actor} · {entry.timestamp}
                    </span>
                  </div>
                  <div className="compact-right">
                    <EvidenceLink
                      evidenceId={entry.evidenceId}
                      context={`${entry.id} evidence`}
                    >
                      {entry.evidenceId}
                    </EvidenceLink>
                  </div>
                </li>
              ))}
            </ul>
          </section>
        </div>
      </div>
    </div>
  );
}
