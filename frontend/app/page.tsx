import Link from "next/link";
import AgentStage from "@/components/AgentStage";
import { getJSON, todayIST } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { buildOpeningParts, extractTeams, formatShortDate } from "@/lib/brief";
import type { DirectoryResponse, VoiceStatus } from "@/lib/rbac";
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
  const { session, cookieHeader } = await requireSession("/");

  const [directory, updates, employees, voiceStatus] = await Promise.all([
    getJSON<DirectoryResponse>("/api/auth/directory", cookieHeader),
    getJSON<UpdateRow[]>("/api/updates", cookieHeader),
    getJSON<Employee[]>("/api/employees", cookieHeader),
    getJSON<VoiceStatus>("/api/voice/status", cookieHeader),
  ]);

  const availableDates = Array.from(new Set(updates.map((u) => u.update_date))).sort();
  const latest = availableDates[availableDates.length - 1] ?? null;
  const date = searchParams.date ?? latest ?? todayIST();

  const [report, commitments] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(date)}`, cookieHeader),
    getJSON<Commitment[]>(`/api/commitments?as_of=${encodeURIComponent(date)}`, cookieHeader),
  ]);

  const dayUpdates = updates.filter((u) => u.update_date === date);
  const teams = extractTeams(employees);
  const opening = buildOpeningParts(report, dayUpdates);
  const previewState = parsePreviewState(searchParams.previewState);
  const visibleRolesCount = directory.roleCoverage.filter((r) => r.visible).length;

  return (
    <>
      <div className="context-row">
        <div className="context-tags">
          <span className="sticker lime">{formatShortDate(date)}</span>
          <span className="sticker" style={{ background: session.roleTone }}>
            {session.name} · {session.roleLabel}
          </span>
          <span className="sticker">
            {directory.visibleUsers.length}/{directory.totalUsersInSource} users visible
          </span>
          <span className="sticker">
            {visibleRolesCount}/{directory.roleCoverage.length} roles
          </span>
          <span className={`sticker${voiceStatus.mode === "live" ? " mint" : " sun"}`}>
            {voiceStatus.provider} · {voiceStatus.mode.replace("_", " ")}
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

      {directory.hiddenRoles.length > 0 && (
        <details
          className="panel"
          style={{ marginBottom: 18, padding: "12px 16px", background: "var(--tint)" }}
          aria-label="Role visibility notice"
        >
          <summary
            style={{
              cursor: "pointer",
              listStyle: "none",
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 10,
              flexWrap: "wrap",
            }}
          >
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
        employees={employees}
        allUpdates={updates}
        dayUpdates={dayUpdates}
        commitments={commitments}
        previewState={previewState}
      />
    </>
  );
}
