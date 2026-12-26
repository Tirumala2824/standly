import ViridisLegend, { viridisStepForCount } from "@/components/ViridisLegend";
import { shiftDate } from "@/lib/server";
import type { CallRecord } from "@/lib/types";

const HOURS = [8, 9, 10, 11, 12, 13, 14, 15, 16, 17] as const;
const DAY_NAMES = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] as const;

function shortDayLabel(isoDate: string): string {
  const parts = isoDate.split("-").map(Number);
  if (parts.length !== 3 || parts.some(Number.isNaN)) return isoDate;
  const d = new Date(Date.UTC(parts[0], parts[1] - 1, parts[2]));
  return DAY_NAMES[d.getUTCDay()] ?? isoDate.slice(5);
}

function extractHourUtc(call: CallRecord): number | null {
  const raw = call.created_at;
  if (!raw) return null;
  const parsed = new Date(raw);
  if (Number.isNaN(parsed.getTime())) return null;
  const hour = parsed.getUTCHours();
  if (hour < HOURS[0]) return HOURS[0];
  if (hour > HOURS[HOURS.length - 1]) return HOURS[HOURS.length - 1];
  return hour;
}

export default function StandupActivityHeatmap({
  calls,
  asOfDate,
}: {
  calls: CallRecord[];
  asOfDate: string;
}) {
  const days = [-4, -3, -2, -1, 0].map((offset) => shiftDate(asOfDate, offset));
  const counts = new Map<string, number>();

  for (const call of calls) {
    const day = call.call_date ?? call.created_at?.slice(0, 10);
    if (!day || !days.includes(day)) continue;
    const hour = extractHourUtc(call);
    if (hour === null) continue;
    const k = `${day}-${hour}`;
    counts.set(k, (counts.get(k) ?? 0) + 1);
  }

  return (
    <section className="panel density-heatmap" aria-labelledby="density-heatmap-h">
      <div className="density-head">
        <div>
          <h2 id="density-heatmap-h">Standup activity density</h2>
          <p className="panel-sub">Updates submitted by day and hour (UTC)</p>
        </div>
        <ViridisLegend label="Activity density" compact />
      </div>

      <div className="density-scroll">
        <div className="density-matrix" role="grid" aria-label="Standup activity density by day and hour">
          <div className="density-row density-axis" role="row">
            <span className="density-day" role="columnheader">Day</span>
            {HOURS.map((h) => (
              <span key={h} className="density-hour" role="columnheader">
                {String(h).padStart(2, "0")}h
              </span>
            ))}
          </div>
          {days.map((day) => {
            const label = shortDayLabel(day);
            return (
              <div key={day} className="density-row" role="row">
                <span className="density-day" role="rowheader" title={day}>
                  {label}
                </span>
                {HOURS.map((h) => {
                  const count = counts.get(`${day}-${h}`) ?? 0;
                  const step = viridisStepForCount(count);
                  const hourLabel = `${String(h).padStart(2, "0")}h`;
                  return (
                    <div
                      key={h}
                      className="density-cell"
                      data-step={step}
                      role="gridcell"
                      title={`${label} ${hourLabel}: ${count} ${count === 1 ? "update" : "updates"}`}
                      aria-label={`${label} ${hourLabel}: ${count} ${count === 1 ? "update" : "updates"}`}
                    >
                      <span className="density-cell-count">{count}</span>
                    </div>
                  );
                })}
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}
