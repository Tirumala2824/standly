import Link from "next/link";
import AgentStage from "@/components/AgentStage";
import { getJSON, todayIST } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { buildOpeningParts, extractTeams, formatShortDate } from "@/lib/brief";
import { buildAuthorizedDirectory, loadPolicy } from "@/lib/rbac";
import type { AgentState, Commitment, DailyReport, Employee, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = { searchParams: { date?: string; previewState?: string } };

function parsePreviewState(raw?: string): AgentState | undefined {
  if (raw === "idle" || raw === "listening" || raw === "thinking" || raw === "speaking") {
    return raw;
  }
  return undefined;
}

export default async function BriefPage({ searchParams }: Props) {
  const session = requireSession("/");
  const policy = loadPolicy();

  const [updates, employees] = await Promise.all([
    getJSON<UpdateRow[]>("/api/updates"),
    getJSON<Employee[]>("/api/employees"),
  ]);

  const directory = buildAuthorizedDirectory(
    policy,
    { name: session.name, team: session.team, roleId: session.roleId },
    employees
  );
  const allowedNames = new Set(directory.visibleUsers.map((u) => u.name.toLowerCase()));

  const availableDates = Array.from(new Set(updates.map((u) => u.update_date))).sort();
  const latest = availableDates[availableDates.length - 1] ?? null;
  const date = searchParams.date ?? latest ?? todayIST();

  const [rawReport, rawCommitments] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(date)}`),
    getJSON<Commitment[]>(`/api/commitments?as_of=${encodeURIComponent(date)}`),
  ]);

  // Apply RBAC permission checks as data filters — never silently drop restricted roles.
  const filteredUpdates = updates.filter((u) => allowedNames.has(u.employee_name.toLowerCase()));
  const dayUpdates = filteredUpdates.filter((u) => u.update_date === date);
  const filteredInsights = rawReport.insights.filter((i) =>
    i.employees.some((name) => allowedNames.has(name.toLowerCase()))
  );
  const filteredCommitments = rawCommitments.filter((c) =>
    allowedNames.has(c.employee_name.toLowerCase())
  );

  const report: DailyReport = {
    ...rawReport,
    summary: {
      ...rawReport.summary,
      employees_registered: directory.visibleUsers.length,
      blockers_reported_today: dayUpdates.reduce((sum, u) => sum + u.blockers.length, 0),
      insight_count: filteredInsights.length,
    },
    insights: filteredInsights,
  };

  const teams = extractTeams(employees.filter((e) => allowedNames.has(e.name.toLowerCase())));
  const opening = buildOpeningParts(report, dayUpdates);
  const previewState = parsePreviewState(searchParams.previewState);
  const visibleRolesCount = directory.roleCoverage.filter((r) => r.visible).length;

  return (
    <>
      <div className="context-row">
        <div className="context-tags">
          <span className="sticker lime">{formatShortDate(date)}</span>
          <span className="sticker" style={{ background: session.role.tone }}>
            {session.name} · {session.role.label}
          </span>
          <span className="sticker">
            {directory.visibleUsers.length}/{directory.totalUsersInSource} users visible
          </span>
          <span className="sticker">
            {visibleRolesCount}/{directory.roleCoverage.length} roles
          </span>
          {teams.length > 0 && (
            <span className="sticker">
              {teams.length} team{teams.length === 1 ? "" : "s"}
            </span>
          )}
        </div>

        {availableDates.length > 1 && (
          <nav className="date-tabs" aria-label="Brief dates">
            {availableDates.slice(-5).map((d) => (
              <Link
                key={d}
                href={`/?date=${encodeURIComponent(d)}`}
                className={`date-tab${d === date ? " active" : ""}`}
              >
                {formatShortDate(d)}
              </Link>
            ))}
          </nav>
        )}
      </div>

      {/* Explicit transparency whenever any role or user is filtered by RBAC */}
      {directory.hiddenRoles.length > 0 && (
        <details className="panel" style={{ marginBottom: 18, padding: "12px 16px", background: "var(--tint)" }} aria-label="Role visibility notice">
          <summary style={{ cursor: "pointer", listStyle: "none", display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}>
            <span className="sticker sun">
              {directory.hiddenUsersCount} user{directory.hiddenUsersCount === 1 ? "" : "s"} hidden by role policy ({directory.hiddenRoles.length} role{directory.hiddenRoles.length === 1 ? "" : "s"})
            </span>
            <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
              Show reasons ▾
            </span>
          </summary>
          <div style={{ display: "flex", flexDirection: "column", gap: 6, marginTop: 12, fontSize: 13 }}>
            {directory.hiddenRoles.map((hr) => (
              <div key={hr.roleId} className="mono" style={{ fontSize: 11.5 }}>
                <strong>{hr.roleLabel}</strong> ({hr.count}): {hr.reason}
              </div>
            ))}
          </div>
        </details>
      )}

      <AgentStage
        date={date}
        openingPrefix={opening.prefix}
        openingHighlight={opening.highlight}
        openingSuffix={opening.suffix}
        openingFull={opening.full}
        report={report}
        employees={employees.filter((e) => allowedNames.has(e.name.toLowerCase()))}
        allUpdates={filteredUpdates}
        dayUpdates={dayUpdates}
        commitments={filteredCommitments}
        previewState={previewState}
      />
    </>
  );
}
