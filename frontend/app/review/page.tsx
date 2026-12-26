import type { Metadata } from "next";
import DataTableContainer from "@/components/DataTableContainer";
import FilterLinkTabs from "@/components/FilterLinkTabs";
import ModeBanner from "@/components/ModeBanner";
import ReviewWorkspace from "@/components/ReviewWorkspace";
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
  const proposed = actions.filter((a) => a.state === "proposed");
  const decided = actions.filter((a) => a.state !== "proposed");
  const filterLabel = filter === "all" ? "All" : STATE_LABEL[filter];

  const outcomesSlot = canReview ? (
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
  ) : null;

  return (
    <>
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

      <ReviewWorkspace
        insights={shown}
        proposedActions={proposed}
        decidedActions={decided}
        filterLabel={filterLabel}
        date={date}
        canReview={canReview}
        outcomesSlot={outcomesSlot}
      />
    </>
  );
}
