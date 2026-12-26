import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import StatusTag, { formatStatusLabel } from "@/components/verdo/StatusTag";
import VerdoTable, { type VerdoColumn } from "@/components/verdo/VerdoTable";
import { getEvidenceById } from "@/lib/data";

export const dynamic = "force-dynamic";

export async function generateMetadata({
  params,
}: {
  params: Promise<{ id: string }>;
}): Promise<Metadata> {
  const { id } = await params;
  const record = getEvidenceById(id);
  if (!record) {
    return { title: "Evidence Not Found" };
  }
  return {
    title: `Evidence ${record.evidence.id} — ${record.evidence.title}`,
  };
}

const AUDIT_COLUMNS: VerdoColumn[] = [
  { key: "id", label: "Audit ID" },
  { key: "timestamp", label: "Timestamp" },
  { key: "actor", label: "Actor" },
  { key: "action", label: "Action" },
  { key: "summary", label: "Summary" },
];

export default async function EvidenceDetailPage({
  params,
}: {
  params: Promise<{ id: string }>;
}) {
  const { id } = await params;
  const result = getEvidenceById(id);

  if (!result) {
    notFound();
  }

  const { evidence, auditEntries } = result;

  return (
    <div className="stack-lg">
      <div>
        <Link href={evidence.sourceRoute} className="back-pill">
          ← Back to {evidence.sourceRouteLabel}
        </Link>
      </div>

      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">
            SOURCE EVIDENCE · {evidence.id} · {evidence.sourceSystem.toUpperCase()}
          </span>
          <h1>{evidence.title}</h1>
          <p className="verdo-lede">
            Verified provenance packet backing {evidence.metricLabel.toLowerCase()} ({evidence.metricValue}).
          </p>
        </div>
        <div className="verdo-head-meta">
          <StatusTag status={evidence.status} />
          <StatusTag tone="quiet">{formatStatusLabel(evidence.category)}</StatusTag>
        </div>
      </header>

      <section className="verdo-panel" aria-labelledby="evidence-excerpt-heading">
        <div className="verdo-panel-head">
          <h2 id="evidence-excerpt-heading">Source excerpt</h2>
          <span className="mono" style={{ fontSize: 13, fontWeight: 500 }}>
            {evidence.metricValue}
          </span>
        </div>
        <blockquote className="evidence-excerpt">{evidence.excerpt}</blockquote>
      </section>

      <section className="verdo-panel" aria-labelledby="evidence-provenance-heading">
        <div className="verdo-panel-head">
          <h2 id="evidence-provenance-heading">Provenance & integrity metadata</h2>
          <Link href="/audit" className="verdo-panel-link">
            Open full audit log
          </Link>
        </div>
        <dl className="provenance-grid">
          <div>
            <dt>Evidence ID</dt>
            <dd className="mono">{evidence.id}</dd>
          </div>
          <div>
            <dt>Document reference</dt>
            <dd className="mono">{evidence.documentRef}</dd>
          </div>
          <div>
            <dt>Issuing body</dt>
            <dd>{evidence.issuer}</dd>
          </div>
          <div>
            <dt>Source system</dt>
            <dd>{evidence.sourceSystem}</dd>
          </div>
          <div>
            <dt>Methodology</dt>
            <dd>{evidence.methodology}</dd>
          </div>
          <div>
            <dt>Captured at</dt>
            <dd className="mono">{evidence.capturedAt}</dd>
          </div>
          <div>
            <dt>Linked ledger records</dt>
            <dd className="mono">{evidence.relatedIds.join(", ")}</dd>
          </div>
          <div>
            <dt>SHA-256 digest</dt>
            <dd className="mono">{evidence.sha256}</dd>
          </div>
        </dl>
      </section>

      <section aria-labelledby="evidence-audit-heading">
        <div className="verdo-panel-head" style={{ marginBottom: 12 }}>
          <h2 id="evidence-audit-heading">
            Linked audit trail <span className="mono">({auditEntries.length})</span>
          </h2>
          <Link href={`/audit?q=${encodeURIComponent(evidence.id)}`} className="verdo-panel-link">
            Filter audit log by {evidence.id}
          </Link>
        </div>
        {auditEntries.length === 0 ? (
          <div className="verdo-panel">
            <p style={{ margin: 0, color: "var(--muted)" }}>
              No desk mutations have been logged against {evidence.id} yet.
            </p>
          </div>
        ) : (
          <VerdoTable caption={`Audit trail entries referencing ${evidence.id}`} columns={AUDIT_COLUMNS}>
            {auditEntries.map((entry) => (
              <tr key={entry.id}>
                <td className="mono">{entry.id}</td>
                <td className="mono">{entry.timestamp}</td>
                <td>
                  <div className="cell-name">{entry.actor}</div>
                  <div className="cell-sub">{entry.role}</div>
                </td>
                <td>
                  <StatusTag status={entry.action} />
                </td>
                <td>{entry.summary}</td>
              </tr>
            ))}
          </VerdoTable>
        )}
      </section>
    </div>
  );
}
