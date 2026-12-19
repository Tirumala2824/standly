import Insights from "@/components/Insights";
import KpiCards from "@/components/KpiCards";
import CommitmentsTable from "@/components/CommitmentsTable";
import UpdatesTable from "@/components/UpdatesTable";
import { getJSON, todayIST } from "@/lib/api";
import type { Commitment, DailyReport, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = { searchParams: { date?: string } };

export default async function Dashboard({ searchParams }: Props) {
  const updates = await getJSON<UpdateRow[]>("/api/updates");
  // Default to the latest day with data, so the demo shows seeded history on any calendar day.
  const latest = updates.reduce<string | null>((m, u) => (!m || u.update_date > m ? u.update_date : m), null);
  const date = searchParams.date ?? latest ?? todayIST();

  const [report, commitments, dayUpdates] = await Promise.all([
    getJSON<DailyReport>(`/api/reports/daily?date=${date}`),
    getJSON<Commitment[]>(`/api/commitments?as_of=${date}`),
    Promise.resolve(updates.filter((u) => u.update_date === date)),
  ]);

  return (
    <>
      <h1>Daily team intelligence</h1>
      <div className="sub">
        Report for {date} · Every insight links to the employee updates it came from.
      </div>

      <KpiCards summary={report.summary} />

      <div className="layout">
        <div className="stack">
          <section className="panel">
            <h2>Insights &amp; recommended actions</h2>
            <Insights insights={report.insights} />
          </section>
          <section className="panel">
            <h2>Commitments</h2>
            <CommitmentsTable commitments={commitments} />
          </section>
        </div>
        <div className="stack">
          <section className="panel">
            <h2>Updates reported on {date}</h2>
            <UpdatesTable updates={dayUpdates} />
          </section>
        </div>
      </div>
    </>
  );
}
