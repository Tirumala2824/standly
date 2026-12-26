import type { Metadata } from "next";
import Link from "next/link";
import ActionLink from "@/components/ActionLink";
import ActionQueue from "@/components/ActionQueue";
import CallControls from "@/components/CallControls";
import DataTableContainer from "@/components/DataTableContainer";
import DependencyGraph from "@/components/DependencyGraph";
import InsightCard, { StateChip } from "@/components/InsightCard";
import ModeBanner from "@/components/ModeBanner";
import SetupChecklist, { deriveSetupSteps } from "@/components/SetupChecklist";
import SimulateCallPanel from "@/components/SimulateCallPanel";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatDayMonth, formatShortDate } from "@/lib/brief";
import { hasPermission } from "@/lib/rbac";
import { getAppContext, isIsoDate, shiftDate } from "@/lib/server";
import type {
  Action,
  DailyReport,
  DependencyGraphData,
  Employee,
  MetaSummary,
  TimelineEvent,
  VoiceStatusResponse,
} from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Today | Standly",
};

type Props = { searchParams: Promise<{ date?: string; team?: string }> };

function pct(n: number, d: number) {
  return d > 0 ? `${Math.round((n / d) * 100)}%` : "0%";
}

export default async function DashboardPage({ searchParams }: Props) {
  const sp = await searchParams;
  const { session, cookieHeader } = await requireSession("/");
  const { status, today } = await getAppContext(cookieHeader);
  const date = isIsoDate(sp.date) ? sp.date : today;
  const team = sp.team?.trim() || "";
  const q = `date=${encodeURIComponent(date)}${team ? `&team=${encodeURIComponent(team)}` : ""}`;

  const [report, actions, graph, timeline, meta, employees, voiceStatus] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?${q}`, cookieHeader),
    getJSONOr<Action[]>("/api/actions", cookieHeader, []),
    getJSONOr<DependencyGraphData>(`/api/dependencies/graph?as_of=${date}`, cookieHeader, { as_of: date, nodes: [], edges: [], promises: [] }),
    getJSONOr<TimelineEvent[]>(`/api/timeline?date=${date}`, cookieHeader, []),
    getJSONOr<MetaSummary | null>("/api/meta/summary", cookieHeader, null),
    getJSONOr<Employee[]>("/api/employees", cookieHeader, []),
    getJSONOr<VoiceStatusResponse | null>("/api/voice/status", cookieHeader, null),
  ]);

  const canReview = hasPermission(session.permissions, "commitments:verify");
  const canCall = hasPermission(session.permissions, "calls:initiate");
  const canManageConnectors = hasPermission(session.permissions, "connectors:manage");
  const canManageAccounts =
    hasPermission(session.permissions, "accounts:manage") ||
    hasPermission(session.permissions, "roles:manage");
  const s = report.summary;
  const isDemo = Boolean(status?.is_demo);
  const isBlankWorkspace = !isDemo && employees.length === 0;
  const setupSteps = isDemo
    ? []
    : deriveSetupSteps({
        employees,
        voiceStatus,
        status,
        meta,
        updatesToday: s.updates_today,
        callsCompleted: s.calls_completed,
        canManageConnectors,
        canManageAccounts,
      });
  const showSetupChecklist = !isDemo && setupSteps.some((step) => !step.done);
  const empById = new Map(employees.map((e) => [e.id, e]));
  const employeeIds = Object.fromEntries(employees.map((e) => [e.name, e.id]));
  const teams = Array.from(new Set(employees.map((e) => e.team).filter(Boolean))).sort() as string[];

  const attention = report.insights.filter((i) => i.needs_review);
  const circular = report.insights.filter((i) => i.kind === "circular_dependency");
  const recurring = report.insights.filter((i) => i.kind === "recurring_blocker");
  const proposed = actions.filter((a) => a.state === "proposed");
  const dayDates = [-2, -1, 0, 1].map((d) => shiftDate(today, d)).filter((d) => d <= today);
  const hasData = s.updates_today > 0 || s.calls_pending > 0 || report.insights.length > 0;
  const latestData = meta?.latest_update_date ?? undefined;
  const promises = graph.promises ?? [];
  const graphForTeam = team
    ? { ...graph, edges: graph.edges.filter((e) => [e.from_id, e.to_id].some((id) => empById.get(id)?.team === team)) }
    : graph;
  graphForTeam.nodes = graph.nodes.filter((n) => graphForTeam.edges.some((e) => e.from_id === n.id || e.to_id === n.id));

  return (
    <>
      <ModeBanner status={status} canReset={canReview} />

      <header className="page-head">
        <div>
          <span className="eyebrow">
            {formatDayMonth(date)} {date === today ? "· today" : ""} {team ? `· ${team}` : isBlankWorkspace ? "· workspace setup" : "· all teams you can see"}
          </span>
          <h1>
            {isBlankWorkspace ? (
              <>
                <span className="hl-ink">Set up your workspace</span> for its first standup
              </>
            ) : attention.length > 0 ? (
              <>
                <span className="hl-ink">{attention.length} thing{attention.length === 1 ? "" : "s"}</span> need your attention
              </>
            ) : (
              "Nothing needs your attention"
            )}
          </h1>
          <p className="lede">
            {isBlankWorkspace ? (
              "No engineers are registered yet. Import your team roster, confirm call consent, and check voice provider status to run your first standup."
            ) : (
              <>
                {s.calls_completed} of {s.eligible_engineers} eligible engineers have given an update
                {s.not_called_yet ? `, ${s.not_called_yet} not called yet` : ""}.{" "}
                {circular.length ? `${circular.length} pair${circular.length === 1 ? " is" : "s are"} waiting on each other. ` : ""}
                {recurring.length ? `${recurring.length} blocker${recurring.length === 1 ? " keeps" : "s keep"} coming back.` : ""}
              </>
            )}
          </p>
        </div>
        {!isBlankWorkspace ? (
          <div className="head-controls no-print">
            <nav className="date-tabs" aria-label="Day">
              {dayDates.map((d) => (
                <Link
                  key={d}
                  href={`/?date=${d}${team ? `&team=${encodeURIComponent(team)}` : ""}`}
                  className={`date-tab${d === date ? " active" : ""}`}
                  aria-current={d === date ? "date" : undefined}
                >
                  {formatDayMonth(d)}
                </Link>
              ))}
            </nav>
            <form method="get" action="/">
              <input type="hidden" name="date" value={date} />
              <label className="sr-only" htmlFor="team">Team</label>
              <select id="team" name="team" className="team-select" defaultValue={team}>
                <option value="">All teams</option>
                {teams.map((t) => (
                  <option key={t} value={t}>{t}</option>
                ))}
              </select>{" "}
              <button type="submit" className="btn-ghost btn-sm">Apply</button>
            </form>
          </div>
        ) : null}
      </header>

      {isBlankWorkspace ? (
        <SetupChecklist steps={setupSteps} />
      ) : (
        <>
          {showSetupChecklist ? (
            <div style={{ marginBottom: 24 }}>
              <SetupChecklist steps={setupSteps} compact />
            </div>
          ) : null}

          {!hasData && latestData && latestData !== date ? (
            <div className="callout-dashed" style={{ marginBottom: 24 }}>
              No updates are stored for {formatShortDate(date)} yet. The latest are from{" "}
              <Link href={`/?date=${latestData}`}>{formatShortDate(latestData)}</Link>.
            </div>
          ) : null}

      <section className="kpi-strip" aria-label="Today in numbers">
        <div className="kpi">
          <span className="kpi-label">Updates received</span>
          <span className="kpi-value">
            {s.calls_completed}<small> / {s.eligible_engineers}</small>
          </span>
          <span className="kpi-bar" aria-hidden="true">
            <span style={{ width: pct(s.calls_completed, s.eligible_engineers), background: "var(--ink)" }} />
            <span style={{ width: pct(s.calls_pending, s.eligible_engineers), background: "var(--warn)" }} />
            <span style={{ width: pct(s.calls_failed, s.eligible_engineers), background: "var(--neg)" }} />
          </span>
          <span className="kpi-note">
            {s.calls_pending} pending · {s.calls_failed} missed · {s.not_called_yet} not called · {s.skipped_today} skipped
          </span>
        </div>
        <div className="kpi" data-tone={s.needs_review ? "neg" : undefined}>
          <span className="kpi-label">Needs review</span>
          <span className="kpi-value">{s.needs_review}</span>
          <span className="kpi-note">{s.new_insights} new today</span>
        </div>
        <div className="kpi">
          <span className="kpi-label">Dependency alerts</span>
          <span className="kpi-value">{circular.length}<small> circular</small></span>
          <span className="kpi-note">{graph.edges.length} stated waits in the last 3 days</span>
        </div>
        <div className="kpi">
          <span className="kpi-label">Active blockers</span>
          <span className="kpi-value">{s.active_blockers}</span>
          <span className="kpi-note">{s.blockers_reported_today} reported today · {recurring.length} recurring</span>
        </div>
        <div className="kpi">
          <span className="kpi-label">Open commitments</span>
          <span className="kpi-value">{s.commitments_incomplete}</span>
          <span className="kpi-note">{s.awaiting_verification} reported done, not verified</span>
        </div>
        <div className="kpi">
          <span className="kpi-label">Waiting for approval</span>
          <span className="kpi-value">{proposed.length}</span>
          <span className="kpi-note">nothing runs without you</span>
        </div>
      </section>

      <div className="dash-grid">
        <div className="dash-col">
          <section className="panel" aria-labelledby="attention-h">
            <div className="panel-head">
              <h2 id="attention-h">Needs attention</h2>
              <ActionLink variant="meta" arrow="right" href={`/review?date=${date}`} selfDescribing>
                Review queue ({attention.length})
              </ActionLink>
            </div>
            <p className="panel-sub">Highest impact first. Every card quotes the updates behind it; your decision is stored, nothing is sent.</p>
            {attention.length === 0 ? (
              <div className="empty-box">Every insight for {formatShortDate(date)} has a decision.</div>
            ) : (
              <div className="insight-list">
                {attention.slice(0, 5).map((i) => (
                  <InsightCard key={i.id} insight={i} date={date} canReview={canReview} />
                ))}
              </div>
            )}
          </section>

        </div>

        <div className="dash-col">
          <section className="panel" aria-labelledby="approve-h">
            <div className="panel-head">
              <h2 id="approve-h">Waiting for your approval</h2>
              <span className="count">{proposed.length}</span>
            </div>
            <ActionQueue actions={proposed.slice(0, 4)} canDecide={canReview} date={date} />
          </section>

          {status?.is_demo && canCall && date === today ? (
            <section className="panel" aria-labelledby="sim-h">
              <div className="panel-head">
                <h2 id="sim-h">Run a standup</h2>
                <span className="source-badge" data-source="simulated">simulated</span>
              </div>
              <SimulateCallPanel scenarios={status.scenarios} employeeIds={employeeIds} />
            </section>
          ) : null}

          <section className="panel" aria-labelledby="notcalled-h">
            <div className="panel-head">
              <h2 id="notcalled-h">Not called yet</h2>
              <span className="count">{report.not_called_yet.length}</span>
            </div>
            {report.not_called_yet.length === 0 ? (
              <div className="empty-box">
                {s.eligible_engineers === 0
                  ? "No consented engineers are eligible to be called yet."
                  : "Everyone eligible has been called."}
              </div>
            ) : (
              <ul className="side-list">
                {report.not_called_yet.slice(0, 8).map((p) => {
                  const e = empById.get(p.employee_id);
                  return (
                    <li key={p.employee_id}>
                      <div className="side-row">
                        <div>
                          <span className="side-title">{p.employee}</span>
                          <span className="side-sub">
                            {e?.team || "No team"} · window {e?.calling_window_start}–{e?.calling_window_end}
                          </span>
                        </div>
                        {date === today ? (
                          <CallControls
                            employeeId={p.employee_id}
                            employeeName={p.employee}
                            consent={Boolean(e?.consent)}
                            canCall={canCall}
                            skipping={e?.skipping_today}
                          />
                        ) : null}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>

          <section className="panel" aria-labelledby="promise-h">
            <div className="panel-head">
              <h2 id="promise-h">Promises between teammates</h2>
              <span className="count">{promises.length}</span>
            </div>
            {promises.length === 0 ? (
              <div className="empty-box">No open promises. They appear when someone gives a teammate an ETA on a call.</div>
            ) : (
              <ul className="side-list">
                {promises.map((p) => (
                  <li key={p.id}>
                    <span className="side-title">
                      {p.owner_name} → {p.beneficiary_name}
                    </span>
                    <span className="side-sub">
                      {p.subject} · due {p.due_time ? `${p.due_time}, ` : ""}
                      {formatShortDate(p.due_date)} · {p.effective_state === "past_due" ? "past due" : "open"}
                    </span>
                    {p.quote ? (
                      <span className="explain">
                        “{p.quote}”
                        {p.source_call_id ? (
                          <>
                            {" · "}
                            <ActionLink
                              variant="meta"
                              href={`/calls/${p.source_call_id}`}
                              srContext={`for ${p.owner_name}'s promise to ${p.beneficiary_name}`}
                            >
                              call
                            </ActionLink>
                          </>
                        ) : null}
                      </span>
                    ) : null}
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section className="panel" aria-labelledby="timeline-h">
            <div className="panel-head">
              <h2 id="timeline-h">Today&apos;s timeline</h2>
              <span className="count">{timeline.length}</span>
            </div>
            {timeline.length === 0 ? (
              <div className="empty-box">No events on {formatShortDate(date)}.</div>
            ) : (
              <ol className="timeline">
                {timeline.slice(0, 10).map((t, i) => (
                  <li key={i} data-type={t.type}>
                    <span className="t-meta">
                      {t.employee}
                      {t.source === "simulated" ? " · simulated call" : t.source === "seed" ? " · seeded" : ""}
                    </span>
                    {t.call_id ? <Link href={`/calls/${t.call_id}`}>{t.text}</Link> : t.text}
                  </li>
                ))}
              </ol>
            )}
          </section>
        </div>
      </div>

      <section className="panel" style={{ marginTop: 24 }} aria-labelledby="graph-h">
        <div className="panel-head">
          <h2 id="graph-h">Who is waiting on whom</h2>
          <ActionLink variant="meta" arrow="right" href={`/dependencies?date=${date}`} selfDescribing>
            Blockers and dependencies
          </ActionLink>
        </div>
        <p className="panel-sub">Only stated waits from blocker updates. A name mentioned in passing is never an edge.</p>
        <DependencyGraph graph={graphForTeam} />
      </section>

      {recurring.length > 0 ? (
        <section className="panel" style={{ marginTop: 24 }} aria-labelledby="recurring-h">
          <div className="panel-head">
            <h2 id="recurring-h">Blockers that keep coming back</h2>
            <span className="count">{recurring.length}</span>
          </div>
          <DataTableContainer
            labelledBy="recurring-h"
            columns={[
              { label: "Engineer" },
              { label: "Blocker, latest wording" },
              { label: "Days" },
              { label: "Since" },
              { label: "Decision" },
            ]}
          >
            {recurring.map((i) => (
              <tr key={i.id}>
                <td className="cell-name">{i.employees[0]}</td>
                <td>
                  <Link href={`/items/${i.id}?date=${date}`}>“{i.evidence[i.evidence.length - 1]?.quote}”</Link>
                </td>
                <td className="mono">{i.days_reported}</td>
                <td className="mono">{formatShortDate(i.first_seen ?? null)}</td>
                <td>
                  <StateChip state={i.state} />
                </td>
              </tr>
            ))}
          </DataTableContainer>
        </section>
      ) : null}
        </>
      )}
    </>
  );
}
