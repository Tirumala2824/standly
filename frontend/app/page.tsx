import Link from "next/link";
import AgentStage from "@/components/AgentStage";
import { getJSON, todayIST } from "@/lib/api";
import { buildOpeningLine, formatShortDate, uniqueInsights } from "@/lib/brief";
import type { AgentState, Commitment, DailyReport, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = { searchParams: { date?: string; previewState?: string } };

function parsePreviewState(raw?: string): AgentState | undefined {
  if (raw === "idle" || raw === "listening" || raw === "thinking" || raw === "speaking") {
    return raw;
  }
  return undefined;
}

export default async function BriefPage({ searchParams }: Props) {
  const updates = await getJSON<UpdateRow[]>("/api/updates");
  const availableDates = Array.from(new Set(updates.map((u) => u.update_date))).sort();
  const latest = availableDates[availableDates.length - 1] ?? null;
  const date = searchParams.date ?? latest ?? todayIST();

  const [report, commitments] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(date)}`),
    getJSON<Commitment[]>(`/api/commitments?as_of=${encodeURIComponent(date)}`),
  ]);

  const dayUpdates = updates.filter((u) => u.update_date === date);
  const sorted = uniqueInsights(report.insights);
  const briefItems = sorted.slice(0, 4);
  const remainingItems = sorted.slice(4);
  const openingLine = buildOpeningLine(report, dayUpdates);
  const previewState = parsePreviewState(searchParams.previewState);

  return (
    <>
      <div className="channel-meta">
        <div className="channel-meta-left">
          <span className="eyebrow">CH-01 · {formatShortDate(date)}</span>
          <span className="eyebrow">
            {dayUpdates.length} update{dayUpdates.length === 1 ? "" : "s"} logged
          </span>
        </div>
        {availableDates.length > 1 && (
          <nav className="date-switcher" aria-label="Brief date">
            {availableDates.slice(-4).map((d) => (
              <Link
                key={d}
                href={`/?date=${encodeURIComponent(d)}`}
                className={`date-chip${d === date ? " active" : ""}`}
              >
                {d}
              </Link>
            ))}
          </nav>
        )}
      </div>

      <AgentStage
        date={date}
        openingLine={openingLine}
        briefItems={briefItems}
        remainingItems={remainingItems}
        report={report}
        allUpdates={updates}
        dayUpdates={dayUpdates}
        commitments={commitments}
        previewState={previewState}
      />
    </>
  );
}
