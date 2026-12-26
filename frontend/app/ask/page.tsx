import type { Metadata } from "next";
import Link from "next/link";
import AgentStage from "@/components/AgentStage";
import { getJSON, getJSONOr, todayIST } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { Tag } from "@/components/Tags";
import { buildOpeningParts, extractTeams, formatDayMonth } from "@/lib/brief";
import { isIsoDate } from "@/lib/server";
import type { DirectoryResponse, VoiceStatus } from "@/lib/rbac";
import type { AgentState, Commitment, DailyReport, Employee, MetaSummary, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Ask",
};

type Props = { searchParams: Promise<{ date?: string; previewState?: string }> };

function parsePreviewState(raw?: string): AgentState | undefined {
  if (raw === "idle" || raw === "listening" || raw === "thinking" || raw === "speaking") {
    return raw;
  }
  return undefined;
}

export default async function BriefPage({ searchParams }: Props) {
  const sp = await searchParams;
  const { cookieHeader } = await requireSession("/ask");

  const loadDayData = (d: string) =>
    Promise.all([
      getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(d)}`, cookieHeader),
      getJSON<Commitment[]>(`/api/commitments?as_of=${encodeURIComponent(d)}`, cookieHeader),
      getJSON<UpdateRow[]>(`/api/updates?date=${encodeURIComponent(d)}`, cookieHeader),
    ]);

  const directoryPromise = getJSON<DirectoryResponse>("/api/auth/directory", cookieHeader);
  const metaPromise = getJSON<MetaSummary>("/api/meta/summary", cookieHeader);
  const employeesPromise = getJSONOr<Employee[]>("/api/employees", cookieHeader, []);
  const voiceStatusPromise = getJSON<VoiceStatus>("/api/voice/status", cookieHeader);

  let date: string;
  let directory: DirectoryResponse;
  let meta: MetaSummary;
  let employees: Employee[];
  let voiceStatus: VoiceStatus;
  let report: DailyReport;
  let commitments: Commitment[];
  let dayUpdates: UpdateRow[];

  if (isIsoDate(sp.date)) {
    date = sp.date;
    [directory, meta, employees, voiceStatus, [report, commitments, dayUpdates]] = await Promise.all([
      directoryPromise,
      metaPromise,
      employeesPromise,
      voiceStatusPromise,
      loadDayData(sp.date),
    ]);
  } else {
    const dayDataPromise = metaPromise.then(async (m) => {
      const resolvedDate = m.latest_update_date ?? todayIST();
      const dayData = await loadDayData(resolvedDate);
      return { resolvedDate, dayData };
    });
    let resolved: { resolvedDate: string; dayData: [DailyReport, Commitment[], UpdateRow[]] };
    [directory, meta, employees, voiceStatus, resolved] = await Promise.all([
      directoryPromise,
      metaPromise,
      employeesPromise,
      voiceStatusPromise,
      dayDataPromise,
    ]);
    date = resolved.resolvedDate;
    [report, commitments, dayUpdates] = resolved.dayData;
  }

  const availableDates = meta.available_update_dates;
  const teams = extractTeams(employees);
  const opening = buildOpeningParts(report, dayUpdates);
  const previewState = parsePreviewState(sp.previewState);
  const visibleRolesCount = directory.roleCoverage.filter((r) => r.visible).length;

  // Ask Standly speaks with the browser's own speech synthesis; Bolna is only used for standup calls.
  const voiceLine = `Browser voice · calls: ${voiceStatus.mode.replace("_", " ")}`;

  return (
    <>
      <div className="context-row">
        <p className="context-meta">
          <span>
            <strong>{directory.visibleUsers.length}</strong> of <strong>{directory.totalUsersInSource}</strong> people visible
          </span>
          <span>
            <strong>{visibleRolesCount}</strong> of <strong>{directory.roleCoverage.length}</strong> roles
          </span>
          {teams.length > 0 && (
            <span>
              <strong>{teams.length}</strong> team{teams.length === 1 ? "" : "s"}
            </span>
          )}
        </p>

        {availableDates.length > 1 && (
          <nav className="date-tabs" aria-label="Brief dates">
            {availableDates.slice(-5).map((d) => (
              <Link
                key={d}
                href={`/ask?date=${encodeURIComponent(d)}`}
                className={`date-tab${d === date ? " active" : ""}`}
                aria-current={d === date ? "date" : undefined}
              >
                {formatDayMonth(d)}
              </Link>
            ))}
          </nav>
        )}
      </div>

      {directory.hiddenRoles.length > 0 && (
        <details className="notice" aria-label="Role visibility notice">
          <summary>
            <Tag tone="warn">
              {directory.hiddenUsersCount} {directory.hiddenUsersCount === 1 ? "person" : "people"} hidden by role policy
              {" "}({directory.hiddenRoles.length} role{directory.hiddenRoles.length === 1 ? "" : "s"})
            </Tag>
            <span className="notice-toggle">Show reasons</span>
          </summary>
          <ul className="notice-list">
            {directory.hiddenRoles.map((hr) => (
              <li key={hr.roleId}>
                {hr.roleLabel} <span className="mono">({hr.count})</span>: {hr.reason}
              </li>
            ))}
          </ul>
        </details>
      )}

      <AgentStage
        date={date}
        openingPrefix={opening.prefix}
        openingHighlight={opening.highlight}
        openingSuffix={opening.suffix}
        openingFacts={opening.facts}
        openingFull={opening.full}
        voiceLine={voiceLine}
        report={report}
        employees={employees}
        totalUpdatesCount={meta.total_updates_count}
        dayUpdates={dayUpdates}
        commitments={commitments}
        previewState={previewState}
      />
    </>
  );
}
