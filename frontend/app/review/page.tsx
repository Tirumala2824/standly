import type { Metadata } from "next";
import ActionQueue from "@/components/ActionQueue";
import DataTableContainer from "@/components/DataTableContainer";
import FilterLinkTabs from "@/components/FilterLinkTabs";
import IncidentBanner, { type IncidentItem } from "@/components/IncidentBanner";
import InsightCard from "@/components/InsightCard";
import ModeBanner from "@/components/ModeBanner";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatDayMonth } from "@/lib/brief";
import { STATE_LABEL } from "@/lib/labels";
import { hasPermission } from "@/lib/rbac";
import { getAppContext, isIsoDate } from "@/lib/server";
import type { Action, Insight, InsightState } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Review",
};

const FILTERS: (InsightState | "all")[] = ["open", "clarification_requested", "accepted", "deferred", "resolved", "dismissed", "all"];

type QualityByKindRow = { kind: string; reviewed: number; accepted: number; dismissed: number; acceptance: number | null };
type Quality = { by_kind: QualityByKindRow[] | Record<string, Partial<QualityByKindRow>> };

export default async function ReviewPage({ searchParams }: { searchParams: Promise<{ date?: string; state?: string }> }) {
  const sp = await searchParams;
  const { session, cookieHeader } = await requireSession("/review");
  const { status, today } = await getAppContext(cookieHeader);
  const date = isIsoDate(sp.date) ? sp.date : today;
  const filter = (FILTERS as string[]).includes(sp.state ?? "") ? (sp.state as InsightState | "all") : "open";
  const canReview = hasPermission(session.permissions, "commitments:verify");

  const [insights, actions, quality] = await Promise.all([
    getJSON<Insight[]>(`/api/insights?as_of=${date}`, cookieHeader),
    getJSONOr<Action[]>("/api/actions", cookieHeader, []),
    canReview ? getJSONOr<Quality>("/api/quality", cookieHeader, { by_kind: [] }) : Promise.resolve({ by_kind: [] } as Quality),
  ]);
  const byKindRows: QualityByKindRow[] = Array.isArray(quality.by_kind)
    ? quality.by_kind
    : Object.entries(quality.by_kind ?? {}).map(([kind, v]) => ({
        kind: v?.kind ?? kind,
        reviewed: v?.reviewed ?? 0,
        accepted: v?.accepted ?? 0,
        dismissed: v?.dismissed ?? 0,
        acceptance: v?.acceptance ?? null,
      }));
  const counts = new Map<string, number>();
  for (const i of insights) counts.set(i.state ?? "open", (counts.get(i.state ?? "open") ?? 0) + 1);
  const shown = filter === "all" ? insights : insights.filter((i) => (i.state ?? "open") === filter);
  const decided = actions.filter((a) => a.state !== "proposed");
  const openInsights = insights.filter((i) => (i.state ?? "open") === "open");
  const urgentHighOpen = openInsights.filter((i) => i.severity === "high" && i.kind !== "circular_dependency");
  const urgentCircularOpen = openInsights.filter((i) => i.kind === "circular_dependency");
  const openQueueHref =
    filter === "open" || filter === "all"
      ? "#review-insights-h"
      : `/review?date=${date}&state=open#review-insights-h`;
  const incidentItems: IncidentItem[] = [
    {
      id: "review-high-open",
      count: urgentHighOpen.length,
      summary: `${urgentHighOpen.length} high-severity open ${urgentHighOpen.length === 1 ? "item" : "items"}`,
      href: openQueueHref,
      actionLabel: "Jump to open queue ↓",
      severity: "critical",
    },
    {
      id: "review-circular-open",
      count: urgentCircularOpen.length,
      summary: `${urgentCircularOpen.length} open circular ${urgentCircularOpen.length === 1 ? "dependency" : "dependencies"}`,
      href: openQueueHref,
      actionLabel: "Review open queue ↓",
      severity: "critical",
    },
  ];

  return (
    <>
      <IncidentBanner routeKey="review" items={incidentItems} />
      <ModeBanner status={status} canReset={canReview} />
      <header className="page-head">
        <div>
          <span className="eyebrow">Review and approval · {formatDayMonth(date)}</span>
          <h1>Decide what is real</h1>
          <p className="lede">
            Accept, resolve, dismiss with a reason, or ask the engineer on their next call. Each decision is stored with the evidence
            it was made on, and becomes a label for tuning. Standly never acts on an insight by itself.
          </p>
        </div>
      </header>

      <FilterLinkTabs
        label="Filter by decision"
        items={FILTERS.map((f) => ({
          id: f,
          href: `/review?date=${date}&state=${f}`,
          label: f === "all" ? "All" : STATE_LABEL[f],
          count: f === "all" ? insights.length : counts.get(f) ?? 0,
          active: f === filter,
        }))}
      />

      <div className="dash-grid">
        <section className="dash-col" aria-labelledby="review-insights-h">
          <h2 id="review-insights-h" className="sr-only">
            Insights ({filter === "all" ? "All" : STATE_LABEL[filter]})
          </h2>
          {shown.length === 0 ? (
            <div className="empty-box">Nothing in “{filter === "all" ? "All" : STATE_LABEL[filter]}” for this day.</div>
          ) : (
            <div className="insight-list">
              {shown.map((i) => (
                <InsightCard key={i.id} insight={i} date={date} canReview={canReview} quoteLimit={3} />
              ))}
            </div>
          )}
        </section>
        <div className="dash-col">
          <section className="panel">
            <div className="panel-head">
              <h2>Approval queue</h2>
              <span className="count">{actions.filter((a) => a.state === "proposed").length} proposed</span>
            </div>
            <ActionQueue actions={actions.filter((a) => a.state === "proposed")} canDecide={canReview} date={date} />
          </section>
          <section className="panel">
            <div className="panel-head">
              <h2>Decided</h2>
              <span className="count">{decided.length}</span>
            </div>
            <ActionQueue actions={decided.slice(0, 8)} canDecide={false} date={date} />
          </section>
          {canReview ? (
            <section className="panel">
              <div className="panel-head">
                <h2 id="review-outcomes-h">Review outcomes</h2>
              </div>
              <p className="panel-sub">From your team&apos;s labelled decisions only. Small samples are shown as small samples.</p>
              {byKindRows.length === 0 ? (
                <div className="empty-box">No reviewed insights yet.</div>
              ) : (
                <DataTableContainer
                  labelledBy="review-outcomes-h"
                  columns={[
                    { label: "Insight type" },
                    { label: "Reviewed" },
                    { label: "Accepted" },
                    { label: "Dismissed" },
                  ]}
                >
                  {byKindRows.map((k) => (
                    <tr key={k.kind}>
                      <td>{k.kind.replace(/_/g, " ")}</td>
                      <td className="mono">{k.reviewed}</td>
                      <td className="mono">{k.accepted}</td>
                      <td className="mono">{k.dismissed}</td>
                    </tr>
                  ))}
                </DataTableContainer>
              )}
            </section>
          ) : null}
        </div>
      </div>
    </>
  );
}
