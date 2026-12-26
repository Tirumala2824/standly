import type { Metadata } from "next";
import CommitmentActions from "@/components/CommitmentActions";
import FilterLinkTabs from "@/components/FilterLinkTabs";
import ModeBanner from "@/components/ModeBanner";
import { Tag, commitmentTone } from "@/components/Tags";
import ViridisLegend, { viridisStepForCount } from "@/components/ViridisLegend";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatDayMonth, formatLabel, formatShortDate } from "@/lib/brief";
import { hasPermission } from "@/lib/rbac";
import { getAppContext, isIsoDate } from "@/lib/server";
import type { Commitment } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Commitments",
};

const STEP_LABEL: Record<string, string> = {
  open: "Created",
  in_progress: "In progress",
  blocked: "Blocked",
  reported_done: "Reported done",
  verified: "Lead verified",
};

const VIEWS = ["active", "awaiting", "all"] as const;

export default async function CommitmentsPage({ searchParams }: { searchParams: Promise<{ date?: string; view?: string; q?: string }> }) {
  const sp = await searchParams;
  const { session, cookieHeader } = await requireSession("/commitments");
  const { status, today } = await getAppContext(cookieHeader);
  const date = isIsoDate(sp.date) ? sp.date : today;
  const view = (VIEWS as readonly string[]).includes(sp.view ?? "") ? sp.view : "active";
  const q = (sp.q ?? "").trim().toLowerCase();
  const canAct = hasPermission(session.permissions, "commitments:verify");

  const all = await getJSON<Commitment[]>(`/api/commitments?as_of=${date}&include_events=true`, cookieHeader);
  const filtered = all
    .filter((c) =>
      view === "all" ? true : view === "awaiting" ? c.reported_done && !c.verified : c.effective_status !== "reported_done",
    )
    .filter((c) => !q || `${c.employee_name} ${c.description}`.toLowerCase().includes(q))
    .sort((a, b) => (b.events?.length ?? 0) - (a.events?.length ?? 0) || a.employee_name.localeCompare(b.employee_name));
  const counts = {
    active: all.filter((c) => c.effective_status !== "reported_done").length,
    awaiting: all.filter((c) => c.reported_done && !c.verified).length,
    all: all.length,
  };

  return (
    <>
      <ModeBanner status={status} canReset={canAct} />
      <header className="page-head">
        <div>
          <span className="eyebrow">Commitment memory · as of {formatDayMonth(date)}</span>
          <h1>What people said they would do</h1>
          <p className="lede">
            Each commitment moves only when an update names it. <strong>Reported done</strong> is what the engineer said;{" "}
            <strong>lead verified</strong> is a Tech Lead confirming it. Artifact checks (pull requests, sprint boards) are not connected yet.
          </p>
        </div>
        <form method="get" action="/commitments" className="head-controls no-print">
          <input type="hidden" name="date" value={date} />
          <input type="hidden" name="view" value={view} />
          <label className="sr-only" htmlFor="cq">Search commitments</label>
          <input id="cq" name="q" defaultValue={sp.q ?? ""} placeholder="Search person or work" className="filter-search" />
        </form>
      </header>

      <div className="analytics-surface">
      <ViridisLegend
        label="Commitment touchpoint density"
        steps={[
          { step: 0, label: "0 updates" },
          { step: 1, label: "1–2" },
          { step: 2, label: "3–4" },
          { step: 3, label: "5–6" },
          { step: 4, label: "7+ updates" },
        ]}
      />
      <FilterLinkTabs
        label="Commitment view"
        items={VIEWS.map((v) => ({
          id: v,
          href: `/commitments?date=${date}&view=${v}`,
          label: v === "active" ? "Open" : v === "awaiting" ? "Reported done, not verified" : "All",
          count: counts[v],
          active: v === view,
        }))}
      />

      <section className="panel">
        {filtered.length === 0 ? (
          <div className="empty-box">No commitments in this view.</div>
        ) : (
          filtered.slice(0, 80).map((c) => (
            <div key={c.id} className="commit-row">
              <div>
                <div className="cell-name">{c.employee_name}</div>
                <div>{c.description}</div>
                <div className="side-actions">
                  <Tag tone={commitmentTone(c.effective_status)}>{formatLabel(c.effective_status)}</Tag>
                  <span className="density-badge" data-step={viridisStepForCount(c.events?.length ?? 0)}>
                    {c.events?.length ?? 0} {(c.events?.length ?? 0) === 1 ? "event" : "events"}
                  </span>
                  {c.verified ? <Tag tone="pos">Lead verified{c.verified_by ? ` · ${c.verified_by}` : ""}</Tag> : null}
                  {c.expected_date ? <span className="verify-note">due {formatShortDate(c.expected_date)}</span> : null}
                </div>
                {c.blocker ? <span className="explain">Blocked: “{c.blocker}”</span> : null}
              </div>
              <ol className="commit-steps" aria-label="History">
                {(c.events ?? []).map((e) => (
                  <li key={e.id} className="commit-step" data-status={e.status}>
                    <span className="day">{formatShortDate(e.day)}</span>
                    <span className="st">{STEP_LABEL[e.status] ?? formatLabel(e.status)}</span>
                    <span className="why">
                      {e.actor !== "standly" ? `by ${e.actor}` : (e.note ?? "").replace(/^[a-z ]+: /, "")}
                    </span>
                  </li>
                ))}
              </ol>
              <CommitmentActions id={c.id} status={c.status} verified={c.verified} canAct={canAct} />
            </div>
          ))
        )}
        {filtered.length > 80 ? <p className="explain">Showing 80 of {filtered.length}. Search to narrow down.</p> : null}
      </section>
      </div>
    </>
  );
}
