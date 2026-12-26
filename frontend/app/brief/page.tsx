import type { Metadata } from "next";
import Link from "next/link";
import BriefToolbar from "@/components/BriefToolbar";
import ModeBanner from "@/components/ModeBanner";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatDayMonth, formatShortDate } from "@/lib/brief";
import { hasPermission } from "@/lib/rbac";
import { getAppContext, isIsoDate, shiftDate } from "@/lib/server";
import type { Commitment, DailyReport, Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Daily Brief",
};

/** Daily team brief: shareable, printable, and exportable as Markdown. Work content only. */
export default async function BriefPage({ searchParams }: { searchParams: Promise<{ date?: string; team?: string }> }) {
  const sp = await searchParams;
  const { session, cookieHeader } = await requireSession("/brief");
  const { status, today } = await getAppContext(cookieHeader);
  const date = isIsoDate(sp.date) ? sp.date : today;
  const team = sp.team?.trim() || "";
  const yesterday = shiftDate(date, -1);
  const tq = team ? `&team=${encodeURIComponent(team)}` : "";

  const [r, prev, commitments, employees] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${date}${tq}`, cookieHeader),
    getJSONOr<DailyReport | null>(`/api/reports/daily?date=${yesterday}${tq}`, cookieHeader, null),
    getJSONOr<Commitment[]>(`/api/commitments?as_of=${date}&include_events=true`, cookieHeader, []),
    getJSONOr<Employee[]>("/api/employees", cookieHeader, []),
  ]);
  const teams = Array.from(new Set(employees.map((e) => e.team).filter(Boolean))).sort() as string[];
  const canDispatch = hasPermission(session.permissions, "connectors:dispatch");
  const s = r.summary;
  const prevIds = new Set((prev?.insights ?? []).map((i) => i.id));
  const fresh = r.insights.filter((i) => !prevIds.has(i.id));
  const cleared = (prev?.insights ?? []).filter((i) => !r.insights.some((x) => x.id === i.id));
  const doneToday = commitments.filter((c) => c.events?.some((e) => e.day === date && e.status === "reported_done"));
  const blocked = commitments.filter((c) => c.effective_status !== "reported_done" && c.blocker);
  const conflicts = r.insights.filter((i) => i.kind === "circular_dependency");
  const top = r.insights.filter((i) => i.needs_review).slice(0, 6);

  return (
    <>
      <ModeBanner status={status} canReset={hasPermission(session.permissions, "commitments:verify")} />
      <article className="brief-doc">
        <header className="page-head">
          <div>
            <span className="eyebrow">Daily team brief {team ? `· ${team}` : ""}</span>
            <h1>{formatDayMonth(date)}</h1>
            <p className="lede">Advisory summary for the Tech Lead. Each line cites the update it came from. Reported completion is not verified completion.</p>
          </div>
          <div className="head-controls no-print">
            <BriefToolbar key={`${date}|${team}`} date={date} team={team} teams={teams} canDispatch={canDispatch} />
          </div>
        </header>

        <section className="brief-facts" aria-label="Participation">
          <div><b>{s.calls_completed}/{s.eligible_engineers}</b><span>gave an update</span></div>
          <div><b>{s.commitments_incomplete}</b><span>open commitments</span></div>
          <div><b>{s.active_blockers}</b><span>active blockers</span></div>
          <div><b>{conflicts.length}</b><span>dependency conflicts</span></div>
        </section>
        <p className="explain">
          {s.calls_pending} pending · {s.calls_failed} missed · {s.not_called_yet} not called yet · {s.skipped_today} skipped today ·{" "}
          {s.awaiting_verification} reported done awaiting verification
        </p>

        <h2>Recommended next actions</h2>
        {top.length === 0 ? <p className="cell-muted">Nothing open for review.</p> : (
          <ul>
            {top.map((i) => (
              <li key={i.id}>
                <strong>{i.recommended_action}</strong>{" "}
                <span className="cell-muted">
                  (<Link href={`/items/${i.id}?date=${date}`}>{i.title}</Link>; updates {i.evidence.map((e) => `#${e.update_id}`).join(", ")})
                </span>
              </li>
            ))}
          </ul>
        )}

        <h2>Dependency conflicts</h2>
        {conflicts.length === 0 ? <p className="cell-muted">None detected.</p> : (
          <ul>
            {conflicts.map((i) => (
              <li key={i.id}>
                {i.edited_summary ?? i.body}{" "}
                <span className="cell-muted">{i.evidence.map((e) => `#${e.update_id} ${e.employee}: “${e.quote}”`).join(" · ")}</span>
              </li>
            ))}
          </ul>
        )}

        <h2>Changes since {formatShortDate(yesterday)}</h2>
        <ul>
          {fresh.map((i) => <li key={i.id}>New: {i.title}</li>)}
          {cleared.map((i) => <li key={i.id}>No longer flagged: {i.title}</li>)}
          {fresh.length + cleared.length === 0 ? <li className="cell-muted">No change in flagged items.</li> : null}
        </ul>

        <h2>Reported done today</h2>
        {doneToday.length === 0 ? <p className="cell-muted">Nothing reported done on this day.</p> : (
          <ul>
            {doneToday.map((c) => (
              <li key={c.id}>{c.employee_name}: {c.description} <span className="cell-muted">({c.verified ? "lead verified" : "not verified"})</span></li>
            ))}
          </ul>
        )}

        <h2>Blocked work</h2>
        {blocked.length === 0 ? <p className="cell-muted">No open commitment carries a blocker.</p> : (
          <ul>
            {blocked.slice(0, 15).map((c) => (
              <li key={c.id}>{c.employee_name}: {c.description} <span className="cell-muted">— “{c.blocker}”</span></li>
            ))}
          </ul>
        )}
        <p className="explain" style={{ marginTop: 28 }}>
          Contains work content only: no phone numbers, transcripts or personal details. Generated by Standly from stored updates.
        </p>
      </article>
    </>
  );
}
