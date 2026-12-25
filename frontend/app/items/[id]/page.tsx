import Link from "next/link";
import { notFound } from "next/navigation";
import ItemActionControls from "@/components/ItemActionControls";
import VerifyButton from "@/components/VerifyButton";
import { getJSON, todayIST } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { Tag, commitmentTone, severityTone } from "@/components/Tags";
import { capitalize, cleanTitle, formatLabel, formatShortDate, humanizeDates } from "@/lib/brief";
import { hasPermission } from "@/lib/rbac";
import type { Commitment, DailyReport, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = {
  params: { id: string };
  searchParams: { date?: string };
};

export default async function ItemPage({ params, searchParams }: Props) {
  const { session, cookieHeader } = await requireSession(`/items/${params.id}`);

  const updates = await getJSON<UpdateRow[]>("/api/updates", cookieHeader);
  const latest = updates.reduce<string | null>((m, u) => (!m || u.update_date > m ? u.update_date : m), null);
  const date = searchParams.date ?? latest ?? todayIST();

  const [report, commitments] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(date)}`, cookieHeader),
    getJSON<Commitment[]>(`/api/commitments?as_of=${encodeURIComponent(date)}`, cookieHeader),
  ]);

  const item = report.insights.find((i) => i.id === params.id);
  if (!item) notFound();

  const canVerify = hasPermission(session.permissions, "commitments:verify");
  const updateById = new Map(updates.map((u) => [u.id, u]));
  const empSet = new Set(item.employees);
  const relatedCommitments = commitments.filter((c) => empSet.has(c.employee_name)).slice(0, 6);
  return (
    <article className="stack-lg">
      <div>
        <Link href={`/?date=${encodeURIComponent(date)}`} className="back-pill">
          ← Brief for {formatShortDate(date)}
        </Link>
      </div>

      <header className="hero-panel">
        <div className="context-tags">
          <Tag tone={severityTone(item.severity)}>{capitalize(item.severity)}</Tag>
          <Tag>{formatLabel(item.kind)}</Tag>
          <Tag>{formatLabel(item.status)}</Tag>
        </div>
        <h1>{cleanTitle(item.title)}</h1>
        <p>{humanizeDates(item.body)}</p>
      </header>

      <section className="panel" aria-label="Evidence updates">
        <h2>
          {item.evidence.length} source update{item.evidence.length === 1 ? "" : "s"}
        </h2>
        <div className="evidence-list">
          {item.evidence.map((ev, idx) => {
            const full = updateById.get(ev.update_id);
            return (
              <div key={`${ev.update_id}-${idx}`} className="evidence-card">
                <div className="evidence-meta">
                  <span className="evidence-who">{ev.employee}</span>
                  <span>{formatShortDate(ev.update_date)}</span>
                  <span>
                    Update #{ev.update_id}
                    {full?.call_id ? (
                      <>
                        {" · "}
                        <Link href={`/calls/${full.call_id}`}>Call #{full.call_id}</Link>
                      </>
                    ) : null}
                  </span>
                </div>
                <blockquote>“{ev.quote}”</blockquote>
              </div>
            );
          })}
        </div>
      </section>

      <ItemActionControls
        insightId={item.id}
        date={date}
        actionText={humanizeDates(item.recommended_action)}
        review={item.review ?? null}
        canReview={canVerify}
      />

      {relatedCommitments.length > 0 && (
        <section className="panel">
          <h2>{relatedCommitments.length} related commitment{relatedCommitments.length === 1 ? "" : "s"}</h2>
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th>Engineer</th>
                  <th>Commitment</th>
                  <th>Due</th>
                  <th>Reported status</th>
                  <th>Verified</th>
                </tr>
              </thead>
              <tbody>
                {relatedCommitments.map((c) => (
                  <tr key={c.id}>
                    <td className="cell-name">{c.employee_name}</td>
                    <td>{c.description}</td>
                    <td className="mono">{formatShortDate(c.expected_date) || "No date"}</td>
                    <td>
                      <Tag tone={commitmentTone(c.effective_status)}>{formatLabel(c.effective_status)}</Tag>
                    </td>
                    <td>
                      {c.verified ? (
                        <Tag tone="pos">Verified</Tag>
                      ) : canVerify ? (
                        <VerifyButton commitmentId={c.id} />
                      ) : (
                        <span className="cell-muted">Needs a Tech Lead</span>
                      )}
                    </td>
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
