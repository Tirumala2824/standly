import type { Metadata } from "next";
import ActionLink from "@/components/ActionLink";
import DependencyGraph from "@/components/DependencyGraph";
import ModeBanner from "@/components/ModeBanner";
import RecurringBlockersTable from "@/components/RecurringBlockersTable";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatDayMonth, formatShortDate } from "@/lib/brief";
import { hasPermission } from "@/lib/rbac";
import { getAppContext, isIsoDate } from "@/lib/server";
import type { DependencyGraphData, Insight, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Blockers & Dependencies",
};

export default async function DependenciesPage({ searchParams }: { searchParams: Promise<{ date?: string }> }) {
  const sp = await searchParams;
  const { session, cookieHeader } = await requireSession("/dependencies");
  const { status, today } = await getAppContext(cookieHeader);
  const date = isIsoDate(sp.date) ? sp.date : today;

  const [graph, insights, dayUpdates] = await Promise.all([
    getJSONOr<DependencyGraphData>(`/api/dependencies/graph?as_of=${date}`, cookieHeader, { as_of: date, nodes: [], edges: [], promises: [] }),
    getJSON<Insight[]>(`/api/insights?as_of=${date}`, cookieHeader),
    getJSONOr<UpdateRow[]>(`/api/updates?date=${encodeURIComponent(date)}`, cookieHeader, []),
  ]);
  const recurring = insights.filter((i) => i.kind === "recurring_blocker");
  const ambiguous = insights.filter((i) => i.kind === "ambiguous_dependency");
  const newToday = dayUpdates.filter((u) => u.blockers.length > 0);

  return (
    <>
      <ModeBanner status={status} canReset={hasPermission(session.permissions, "commitments:verify")} />
      <header className="page-head">
        <div>
          <span className="eyebrow">Blocker and dependency intelligence · {formatDayMonth(date)}</span>
          <h1>What is in the way</h1>
          <p className="lede">
            Waits that people stated on their calls, blockers that keep returning, and names Standly could not resolve. Click any
            relationship to see the statements behind it.
          </p>
        </div>
      </header>

      <section className="panel" aria-labelledby="map-h">
        <div className="panel-head">
          <h2 id="map-h">Dependency map</h2>
          <span className="count">{graph.edges.length} stated waits · {graph.edges.filter((e) => e.mutual).length / 2} mutual pair{graph.edges.filter((e) => e.mutual).length === 2 ? "" : "s"}</span>
        </div>
        <DependencyGraph graph={graph} />
      </section>

      <div className="dash-grid" style={{ marginTop: 24 }}>
        <div className="dash-col">
          <section className="panel" aria-labelledby="rec-h">
            <div className="panel-head">
              <h2 id="rec-h">Recurring blockers</h2>
              <span className="count">{recurring.length}</span>
            </div>
            <p className="panel-sub">Same blocker on two or more days, matched by topic not exact words. Three or more days is marked high.</p>
            {recurring.length === 0 ? (
              <div className="empty-box">No blocker has been reported on more than one day.</div>
            ) : (
              <RecurringBlockersTable insights={recurring} date={date} labelledBy="rec-h" expandable />
            )}
          </section>
        </div>
        <div className="dash-col">
          <section className="panel" aria-labelledby="new-h">
            <div className="panel-head">
              <h2 id="new-h">Reported on {formatShortDate(date)}</h2>
              <span className="count">{newToday.length}</span>
            </div>
            {newToday.length === 0 ? (
              <div className="empty-box">No blockers reported on this day.</div>
            ) : (
              <ul className="side-list">
                {newToday.map((u) => (
                  <li key={u.id}>
                    <span className="side-title">{u.employee_name}</span>
                    {u.blockers.map((b, k) => (
                      <span key={k} className="side-sub">
                        “{b}”
                      </span>
                    ))}
                    {u.call_id ? (
                      <ActionLink variant="explain" arrow="right" href={`/calls/${u.call_id}`} srContext={`from ${u.employee_name}`}>
                        Update #{u.id}
                      </ActionLink>
                    ) : null}
                  </li>
                ))}
              </ul>
            )}
          </section>
          <section className="panel" aria-labelledby="amb-h">
            <div className="panel-head">
              <h2 id="amb-h">Unclear who was meant</h2>
              <span className="count">{ambiguous.length}</span>
            </div>
            <p className="panel-sub">A first name shared by several teammates. No dependency is recorded until someone confirms.</p>
            {ambiguous.length === 0 ? (
              <div className="empty-box">Every mention resolved to one person.</div>
            ) : (
              <ul className="side-list">
                {ambiguous.map((i) => (
                  <li key={i.id}>
                    <ActionLink
                      href={`/items/${i.id}?date=${date}`}
                      variant="meta"
                      className="side-title"
                      srContext="ambiguous dependency"
                    >
                      {i.employees[0]}
                    </ActionLink>
                    <span className="side-sub">Could be {i.candidates?.join(" or ")}</span>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      </div>
    </>
  );
}
