import Link from "next/link";
import { notFound } from "next/navigation";
import ItemActionControls from "@/components/ItemActionControls";
import VerifyButton from "@/components/VerifyButton";
import { getJSON, todayIST } from "@/lib/api";
import { formatShortDate, KIND_LABEL } from "@/lib/brief";
import type { Commitment, DailyReport, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = {
  params: { id: string };
  searchParams: { date?: string };
};

export default async function ItemPage({ params, searchParams }: Props) {
  const updates = await getJSON<UpdateRow[]>("/api/updates");
  const latest = updates.reduce<string | null>((m, u) => (!m || u.update_date > m ? u.update_date : m), null);
  const date = searchParams.date ?? latest ?? todayIST();

  const [report, commitments] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(date)}`),
    getJSON<Commitment[]>(`/api/commitments?as_of=${encodeURIComponent(date)}`),
  ]);

  const item = report.insights.find((i) => i.id === params.id);
  if (!item) {
    notFound();
  }

  const updateById = new Map(updates.map((u) => [u.id, u]));
  const empSet = new Set(item.employees);
  const relatedCommitments = commitments.filter((c) => empSet.has(c.employee_name)).slice(0, 4);

  return (
    <article className="item-page">
      <Link href={`/?date=${encodeURIComponent(date)}`} className="back-link">
        ← Back to brief ({formatShortDate(date)})
      </Link>

      <header className="item-hero">
        <div className="eyebrow">
          {KIND_LABEL[item.kind]} · {item.severity} · {item.status}
        </div>
        <h1>{item.title}</h1>
        <p>{item.body}</p>
      </header>

      <section className="evidence-block" aria-label="Source updates behind this item">
        <span className="eyebrow">
          Evidence · {item.evidence.length} quoted update{item.evidence.length === 1 ? "" : "s"}
        </span>
        {item.evidence.map((ev, idx) => {
          const full = updateById.get(ev.update_id);
          return (
            <div key={`${ev.update_id}-${idx}`} className="evidence-quote">
              <blockquote>&ldquo;{ev.quote}&rdquo;</blockquote>
              <div className="evidence-meta">
                <span>{ev.employee}</span>
                <span>·</span>
                <span>{formatShortDate(ev.update_date)}</span>
                <span>·</span>
                <span>Update #{ev.update_id}</span>
                {full?.call_id ? (
                  <>
                    <span>·</span>
                    <Link href={`/calls/${full.call_id}`}>Open call record #{full.call_id} →</Link>
                  </>
                ) : null}
              </div>
            </div>
          );
        })}
      </section>

      <ItemActionControls actionText={item.recommended_action} />

      {relatedCommitments.length > 0 && (
        <section className="panel" aria-label="Related commitments">
          <h2>Related commitments (employee-reported)</h2>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Engineer</th>
                  <th>Commitment</th>
                  <th>Due</th>
                  <th>Status</th>
                  <th>Verified</th>
                </tr>
              </thead>
              <tbody>
                {relatedCommitments.map((c) => (
                  <tr key={c.id}>
                    <td>{c.employee_name}</td>
                    <td>{c.description}</td>
                    <td className="mono">{formatShortDate(c.expected_date)}</td>
                    <td className="mono">{c.effective_status.replace("_", " ")}</td>
                    <td>{c.verified ? "Verified" : <VerifyButton commitmentId={c.id} />}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}
    </article>
  );
}
