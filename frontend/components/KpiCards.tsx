import type { DailyReport } from "@/lib/types";

type Props = { summary: DailyReport["summary"] };

const CARDS: { key: keyof Props["summary"]; label: string }[] = [
  { key: "employees_registered", label: "Employees" },
  { key: "calls_completed", label: "Calls completed" },
  { key: "calls_pending", label: "Calls pending" },
  { key: "blockers_reported_today", label: "Blockers reported" },
  { key: "commitments_incomplete", label: "Open commitments" },
  { key: "insight_count", label: "Insights" },
];

export default function KpiCards({ summary }: Props) {
  return (
    <div className="grid-kpi">
      {CARDS.map((c) => (
        <div className="kpi" key={c.key}>
          <div className="label">{c.label}</div>
          <div className="value">{summary[c.key]}</div>
        </div>
      ))}
    </div>
  );
}
