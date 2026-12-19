import Link from "next/link";
import { notFound } from "next/navigation";
import AccessRestricted from "@/components/AccessRestricted";
import ItemActionControls from "@/components/ItemActionControls";
import VerifyButton from "@/components/VerifyButton";
import { getJSON, todayIST } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatEnum, formatShortDate } from "@/lib/brief";
import { buildAuthorizedDirectory, hasPermission, loadPolicy } from "@/lib/rbac";
import type { Commitment, DailyReport, Employee, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = {
  params: { id: string };
  searchParams: { date?: string };
};

export default async function ItemPage({ params, searchParams }: Props) {
  const session = requireSession(`/items/${params.id}`);
  const policy = loadPolicy();

  const [updates, employees] = await Promise.all([
    getJSON<UpdateRow[]>("/api/updates"),
    getJSON<Employee[]>("/api/employees"),
  ]);
  const latest = updates.reduce<string | null>((m, u) => (!m || u.update_date > m ? u.update_date : m), null);
  const date = searchParams.date ?? latest ?? todayIST();

  const [report, commitments] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(date)}`),
    getJSON<Commitment[]>(`/api/commitments?as_of=${encodeURIComponent(date)}`),
  ]);

  const item = report.insights.find((i) => i.id === params.id);
  if (!item) notFound();

  const dir = buildAuthorizedDirectory(
    policy,
    { name: session.name, team: session.team, roleId: session.roleId },
    employees
  );
  const allowedNames = new Set(dir.visibleUsers.map((u) => u.name.toLowerCase()));
  if (!item.employees.some((e) => allowedNames.has(e.toLowerCase()))) {
    return (
      <AccessRestricted
        roleLabel={session.role.label}
        missingPermission="team:read_all"
        resource={item.title}
      />
    );
  }

  const canVerify = hasPermission(session.role, "commitments:verify");
  const updateById = new Map(updates.map((u) => [u.id, u]));
  const empSet = new Set(item.employees);
  const relatedCommitments = commitments.filter((c) => empSet.has(c.employee_name)).slice(0, 6);
  const sevClass = item.severity === "high" ? "coral" : item.severity === "medium" ? "sun" : "";

  return (
    <article className="stack-lg">
      <div>
        <Link href={`/?date=${encodeURIComponent(date)}`} className="back-pill">
          ← {formatShortDate(date)}
        </Link>
      </div>

      <header className="hero-panel">
        <div className="context-tags">
          <span className={`sticker ${sevClass}`}>{item.severity}</span>
          <span className="sticker">{formatEnum(item.kind)}</span>
          <span className="sticker">{item.status}</span>
        </div>
        <h1>{item.title}</h1>
        <p>{item.body}</p>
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
                <blockquote>“{ev.quote}”</blockquote>
                <div className="evidence-meta">
                  <span>{ev.employee}</span>
                  <span>·</span>
                  <span>{formatShortDate(ev.update_date)}</span>
                  <span>·</span>
                  <span>#{ev.update_id}</span>
                  {full?.call_id ? (
                    <>
                      <span>·</span>
                      <Link href={`/calls/${full.call_id}`}>Call #{full.call_id} →</Link>
                    </>
                  ) : null}
                </div>
              </div>
            );
          })}
        </div>
      </section>

      <ItemActionControls actionText={item.recommended_action} />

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
                  <th>Status</th>
                  <th>Check</th>
                </tr>
              </thead>
              <tbody>
                {relatedCommitments.map((c) => (
                  <tr key={c.id}>
                    <td>{c.employee_name}</td>
                    <td>{c.description}</td>
                    <td className="mono">{formatShortDate(c.expected_date)}</td>
                    <td>
                      <span className={`sticker${c.effective_status === "delayed" ? " coral" : ""}`}>
                        {formatEnum(c.effective_status)}
                      </span>
                    </td>
                    <td>
                      {c.verified ? (
                        <span className="sticker mint">verified</span>
                      ) : canVerify ? (
                        <VerifyButton commitmentId={c.id} />
                      ) : (
                        <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                          not permitted
                        </span>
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
