import type { Metadata } from "next";
import Link from "next/link";
import ActionQueue from "@/components/ActionQueue";
import DataTableContainer from "@/components/DataTableContainer";
import InsightCard from "@/components/InsightCard";
import ModeBanner from "@/components/ModeBanner";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatDayMonth } from "@/lib/brief";
import { STATE_LABEL } from "@/lib/labels";
import { hasPermission } from "@/lib/rbac";
import { getAppContext, isIsoDate } from "@/lib/server";
import type { Action, Insight, InsightState, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Review",
};

const FILTERS: (InsightState | "all")[] = ["open", "clarification_requested", "accepted", "deferred", "resolved", "dismissed", "all"];

type Quality = { by_kind: { kind: string; reviewed: number; accepted: number; dismissed: number; acceptance: number | null }[] };

export default async function ReviewPage({ searchParams }: { searchParams: Promise<{ date?: string; state?: string }> }) {
  const sp = await searchParams;
  const { session, cookieHeader } = await requireSession("/review");
  const { status, today } = await getAppContext(cookieHeader);
  const date = isIsoDate(sp.date) ? sp.date : today;
  const filter = (FILTERS as string[]).includes(sp.state ?? "") ? (sp.state as InsightState | "all") : "open";
  const canReview = hasPermission(session.permissions, "commitments:verify");

  const [insights, actions, updates, quality] = await Promise.all([
    getJSON<Insight[]>(`/api/insights?as_of=${date}`, cookieHeader),
    getJSONOr<Action[]>("/api/actions", cookieHeader, []),
    getJSONOr<UpdateRow[]>("/api/updates", cookieHeader, []),
    canReview ? getJSONOr<Quality>("/api/quality", cookieHeader, { by_kind: [] }) : Promise.resolve({ by_kind: [] } as Quality),
  ]);
  const callByUpdate = new Map(updates.map((u) => [u.id, u.call_id]));
  const counts = new Map<string, number>();
  for (const i of insights) counts.set(i.state ?? "open", (counts.get(i.state ?? "open") ?? 0) + 1);
  const shown = filter === "all" ? insights : insights.filter((i) => (i.state ?? "open") === filter);
  const decided = actions.filter((a) => a.state !== "proposed");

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

      <nav className="tabs-row" aria-label="Filter by decision">
        {FILTERS.map((f) => (
          <Link key={f} href={`/review?date=${date}&state=${f}`} className={`filter-pill${f === filter ? " active" : ""}`}>
            {f === "all" ? "All" : STATE_LABEL[f]} <span className="filter-count">{f === "all" ? insights.length : counts.get(f) ?? 0}</span>
          </Link>
        ))}
      </nav>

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
                <InsightCard key={i.id} insight={i} date={date} canReview={canReview} callByUpdate={callByUpdate} quoteLimit={3} />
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
              {quality.by_kind.length === 0 ? (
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
                  {quality.by_kind.map((k) => (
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
