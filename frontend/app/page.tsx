import Link from "next/link";
import AgentStage from "@/components/AgentStage";
import { getJSON, todayIST } from "@/lib/api";
import { buildOpeningParts, extractTeams, formatShortDate } from "@/lib/brief";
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
  const [updates, employees] = await Promise.all([
    getJSON<UpdateRow[]>("/api/updates"),
    getJSON<Employee[]>("/api/employees"),
  ]);

  const availableDates = Array.from(new Set(updates.map((u) => u.update_date))).sort();
  const latest = availableDates[availableDates.length - 1] ?? null;
  const date = searchParams.date ?? latest ?? todayIST();

  const [report, commitments] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(date)}`),
    getJSON<Commitment[]>(`/api/commitments?as_of=${encodeURIComponent(date)}`),
  ]);

  const dayUpdates = updates.filter((u) => u.update_date === date);
  const teams = extractTeams(employees);
  const opening = buildOpeningParts(report, dayUpdates);
  const previewState = parsePreviewState(searchParams.previewState);

  return (
    <>
      <div className="context-row">
        <div className="context-tags">
          <span className="sticker lime">{formatShortDate(date)}</span>
          <span className="sticker">
            {dayUpdates.length}/{employees.length} reported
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
