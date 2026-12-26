import type { Metadata } from "next";
import Link from "next/link";
import ActionLink from "@/components/ActionLink";
import CollapsiblePanel from "@/components/CollapsiblePanel";
import DependencyGraph from "@/components/DependencyGraph";
import EvidenceQuotes from "@/components/Evidence";
import { StateChip } from "@/components/InsightCard";
import ModeBanner from "@/components/ModeBanner";
import { Tag, severityTone } from "@/components/Tags";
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

const RESOLUTION: Record<string, string> = {
  credential: "Find who owns access for this system and ask them for a date; if nobody does, name an owner.",
  access: "Confirm who approves access and whether a temporary account would unblock the work.",
  api: "Agree the interface (fields, errors, auth) in a short sync, then unblock both sides with a stub.",
  environment: "Check whether a shared environment issue affects others too before treating it as one person's blocker.",
};

function suggestion(text: string): string {
  const t = text.toLowerCase();
  if (/credential|password|key|token/.test(t)) return RESOLUTION.credential;
  if (/access|approval|permission|vpn/.test(t)) return RESOLUTION.access;
  if (/api|contract|schema|documentation|requirements/.test(t)) return RESOLUTION.api;
  if (/staging|environment|server|deploy|database/.test(t)) return RESOLUTION.environment;
  return "Ask who can unblock this, and whether anything else is waiting on it.";
}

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

      <CollapsiblePanel
        panelId="dependency-map"
        title="Dependency map"
        headingId="map-h"
        badge={
          <span className="count">
            {graph.edges.length} stated waits · {graph.edges.filter((e) => e.mutual).length / 2} mutual pair
            {graph.edges.filter((e) => e.mutual).length === 2 ? "" : "s"}
          </span>
        }
      >
        <DependencyGraph graph={graph} />
      </CollapsiblePanel>

      <div className="dash-grid ops-panel-gap">
        <div className="dash-col">
          <CollapsiblePanel
            panelId="recurring-blockers"
            title="Recurring blockers"
            headingId="rec-h"
            badge={<span className="count">{recurring.length}</span>}
          >
            <p className="panel-sub">Same blocker on two or more days, matched by topic not exact words. Three or more days is marked high.</p>
            {recurring.length === 0 ? (
              <div className="empty-box">No blocker has been reported on more than one day.</div>
            ) : (
              <div className="insight-list">
                {recurring.map((i) => (
                  <article key={i.id} className="insight-card" data-severity={i.severity}>
                    <div className="insight-top">
                      <Tag tone={severityTone(i.severity)}>{i.days_reported} days</Tag>
                      <span>since {formatShortDate(i.first_seen ?? null)}</span>
                      <StateChip state={i.state} />
                    </div>
                    <h3 className="insight-title">
                      <Link href={`/items/${i.id}?date=${date}`}>{i.employees[0]}: {i.evidence[i.evidence.length - 1]?.quote}</Link>
                    </h3>
                    <EvidenceQuotes evidence={i.evidence} />
                    <p className="next-step">
                      <strong>Possible resolution:</strong> {suggestion(i.evidence.map((e) => e.quote).join(" "))}{" "}
                      <span className="cell-muted">Suggestion only.</span>
                    </p>
                  </article>
                ))}
              </div>
            )}
          </CollapsiblePanel>
        </div>
        <div className="dash-col">
          <CollapsiblePanel
            panelId="reported-today"
            title={`Reported on ${formatShortDate(date)}`}
            headingId="new-h"
            badge={<span className="count">{newToday.length}</span>}
          >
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
          </CollapsiblePanel>
          <CollapsiblePanel
            panelId="ambiguous-mentions"
            title="Unclear who was meant"
            headingId="amb-h"
            badge={<span className="count">{ambiguous.length}</span>}
          >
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
          </CollapsiblePanel>
        </div>
      </div>
    </>
  );
}
