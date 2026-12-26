import type { Metadata } from "next";
import { notFound } from "next/navigation";
import AccessRestricted from "@/components/AccessRestricted";
import ActionLink from "@/components/ActionLink";
import ActionQueue from "@/components/ActionQueue";
import CollapsiblePanel from "@/components/CollapsiblePanel";
import EvidenceQuotes from "@/components/Evidence";
import { StateChip } from "@/components/InsightCard";
import ReviewControls from "@/components/ReviewControls";
import { Tag, severityTone } from "@/components/Tags";
import { ApiError, getJSON, getJSONOr } from "@/lib/api";
import { getCookieHeader, getSessionFromBackend, requireSession } from "@/lib/auth";
import { formatLabel, formatShortDate, formatStamp } from "@/lib/brief";
import { hasPermission } from "@/lib/rbac";
import { getAppContext, isIsoDate } from "@/lib/server";
import type { Commitment, Insight } from "@/lib/types";

export const dynamic = "force-dynamic";

export async function generateMetadata({
  params,
  searchParams,
}: {
  params: Promise<{ id: string }>;
  searchParams: Promise<{ date?: string }>;
}): Promise<Metadata> {
  const { id } = await params;
  const sp = await searchParams;
  const session = await getSessionFromBackend();
  if (!session) {
    return { title: "Insight Details" };
  }
  try {
    const cookieHeader = await getCookieHeader();
    const date = isIsoDate(sp.date) ? sp.date : (await getAppContext(cookieHeader)).today;
    const item = await getJSON<Insight>(`/api/insights/${encodeURIComponent(id)}?as_of=${date}`, cookieHeader);
    return { title: item.title || "Insight Details" };
  } catch {
    return { title: "Insight Details" };
  }
}

const DECISION_TEXT: Record<string, string> = {
  accepted: "Accepted",
  deferred: "Not now",
  dismissed: "Dismissed",
  resolved: "Resolved",
  clarification_requested: "Asked on next call",
  edited: "Edited interpretation",
};

export default async function InsightPage({ params, searchParams }: { params: Promise<{ id: string }>; searchParams: Promise<{ date?: string }> }) {
  const { id } = await params;
  const sp = await searchParams;
  const { session, cookieHeader } = await requireSession(`/items/${id}`);
  const { today } = await getAppContext(cookieHeader);
  const date = isIsoDate(sp.date) ? sp.date : today;
  let item: Insight;
  try {
    item = await getJSON<Insight>(`/api/insights/${encodeURIComponent(id)}?as_of=${date}`, cookieHeader);
  } catch (err) {
    if (err instanceof ApiError && err.status === 403) {
      return <AccessRestricted roleLabel={session.roleLabel} missingPermission="brief:read" resource={`Item ${id}`} />;
    }
    if (err instanceof ApiError && err.status === 404) {
      notFound();
    }
    throw err;
  }
  const commitments = await getJSONOr<Commitment[]>(`/api/commitments?as_of=${date}`, cookieHeader, []);
  const canReview = hasPermission(session.permissions, "commitments:verify");
  const related = commitments.filter((c) => item.employees.includes(c.employee_name) && c.effective_status !== "reported_done").slice(0, 8);

  return (
    <article className="stack-lg">
      <div>
        <ActionLink href={`/?date=${date}`} variant="pill" arrow="left" selfDescribing>
          Dashboard for {formatShortDate(date)}
        </ActionLink>
      </div>
      <header className="page-head">
        <div>
          <span className="eyebrow">
            <Tag tone={severityTone(item.severity)}>{formatLabel(item.severity)}</Tag> {formatLabel(item.kind)} · first seen{" "}
            {formatShortDate(item.first_seen_date ?? null)} · <StateChip state={item.state} />
          </span>
          <h1>{item.title}</h1>
          <p className="lede">{item.body}</p>
          {item.edited_summary ? <p className="insight-edited">Lead&apos;s reading: {item.edited_summary}</p> : null}
        </div>
      </header>

      <div className="dash-grid">
        <div className="dash-col">
          <CollapsiblePanel
            panelId="evidence"
            routeKey="/items/[id]"
            title="Evidence"
            badge={<span className="count">{item.evidence.length} source update{item.evidence.length === 1 ? "" : "s"}</span>}
          >
            <EvidenceQuotes evidence={item.evidence} />
            {item.candidates?.length ? (
              <p className="explain">Candidates sharing the name: {item.candidates.join(", ")}. A lead can record which one was meant as an alias.</p>
            ) : null}
          </CollapsiblePanel>
          <CollapsiblePanel
            panelId="decision"
            routeKey="/items/[id]"
            title="Decision"
            badge={<StateChip state={item.state} />}
          >
            <p className="next-step" style={{ marginTop: 0 }}>
              <strong>Suggested next step:</strong> {item.recommended_action}
            </p>
            <ReviewControls insightId={item.id} date={date} state={item.state ?? "open"} canReview={canReview} kind={item.kind} />
            <h3 style={{ fontSize: 14, margin: "20px 0 8px" }}>History</h3>
            {item.review_history?.length ? (
              <ul className="history-list">
                {item.review_history.map((r, i) => (
                  <li key={i}>
                    <strong>{DECISION_TEXT[r.decision] ?? r.decision}</strong> by {r.reviewer_name} · {formatStamp(r.reviewed_at)}
                    {r.reason ? ` · ${formatLabel(r.reason)}` : ""}
                    {r.note ? ` · “${r.note}”` : ""}
                  </li>
                ))}
              </ul>
            ) : (
              <p className="cell-muted">No decisions yet.</p>
            )}
          </CollapsiblePanel>
        </div>
        <div className="dash-col">
          <CollapsiblePanel
            panelId="follow-ups"
            routeKey="/items/[id]"
            title="Follow-ups"
            badge={<span className="count">{item.actions?.length ?? 0}</span>}
          >
            <ActionQueue actions={item.actions ?? []} canDecide={canReview} date={date} />
          </CollapsiblePanel>
          {related.length ? (
            <CollapsiblePanel
              panelId="open-commitments"
              routeKey="/items/[id]"
              title="Open commitments involved"
              badge={<span className="count">{related.length}</span>}
            >
              <ul className="side-list">
                {related.map((c) => (
                  <li key={c.id}>
                    <span className="side-title">{c.employee_name}</span>
                    <span className="side-sub">{c.description} · {formatLabel(c.effective_status)}</span>
                  </li>
                ))}
              </ul>
              <ActionLink variant="explain" arrow="right" href={`/commitments?date=${date}`} selfDescribing>
                Commitment timeline
              </ActionLink>
            </CollapsiblePanel>
          ) : null}
        </div>
      </div>
    </article>
  );
}
