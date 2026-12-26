import type { Metadata } from "next";
import Link from "next/link";
import ActionLink from "@/components/ActionLink";
import AccessRestricted from "@/components/AccessRestricted";
import DataTableContainer from "@/components/DataTableContainer";
import FilterLinkTabs from "@/components/FilterLinkTabs";
import CancelCallButton from "@/components/CancelCallButton";
import ModeBanner from "@/components/ModeBanner";
import RetryCallButton from "@/components/RetryCallButton";
import SimulateCallPanel from "@/components/SimulateCallPanel";
import SyncCallsButton from "@/components/SyncCallsButton";
import { Tag, callTone } from "@/components/Tags";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatLabel, formatShortDate, formatStamp } from "@/lib/brief";
import { SOURCE_LABEL } from "@/lib/labels";
import { hasPermission } from "@/lib/rbac";
import { getAppContext, isIsoDate } from "@/lib/server";
import type { CallRecord, Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Calls",
};

const SOURCES = ["all", "live", "simulated", "seed"] as const;
const TERMINAL_STATUSES = new Set(["completed", "failed", "no_answer", "busy", "no_response", "cancelled"]);
const FALLBACK_STATUSES = new Set(["failed", "no_answer", "busy", "no_response", "cancelled", "dry_run"]);
const PENDING_STATUSES = new Set([
  "queued",
  "scheduled",
  "rescheduled",
  "initiated",
  "ringing",
  "in_progress",
  "disconnected",
  "dry_run",
]);
const MISSED_STATUSES = new Set(["failed", "no_answer", "busy", "no_response", "cancelled"]);

export default async function CallsPage({
  searchParams,
}: {
  searchParams: Promise<{ source?: string; status?: string; date?: string }>;
}) {
  const sp = await searchParams;
  const { session, cookieHeader } = await requireSession("/calls");
  const canAll = hasPermission(session.permissions, "calls:read_all");
  const canOwn = hasPermission(session.permissions, "calls:read_own");
  if (!canAll && !canOwn) {
    return <AccessRestricted roleLabel={session.roleLabel} missingPermission="calls:read_all | calls:read_own" resource="Calls" />;
  }
  const dateFilter = isIsoDate(sp.date) ? sp.date : "";
  const statusFilter = sp.status?.trim() || "";
  const callsPath = dateFilter ? `/api/calls?date=${encodeURIComponent(dateFilter)}` : "/api/calls";
  const { status } = await getAppContext(cookieHeader);
  const [calls, employees] = await Promise.all([
    getJSON<CallRecord[]>(callsPath, cookieHeader),
    getJSONOr<Employee[]>("/api/employees", cookieHeader, []),
  ]);
  const source = (SOURCES as readonly string[]).includes(sp.source ?? "") ? sp.source! : "all";
  const matchesStatus = (callStatus: string) => {
    if (!statusFilter) return true;
    if (statusFilter === "pending") return PENDING_STATUSES.has(callStatus);
    if (statusFilter === "missed") return MISSED_STATUSES.has(callStatus);
    return callStatus === statusFilter;
  };
  const shown = calls.filter((c) => (source === "all" || c.source === source) && matchesStatus(c.status));
  const bySource = new Map<string, number>();
  for (const c of calls) bySource.set(c.source, (bySource.get(c.source) ?? 0) + 1);
  const attention = calls.filter((c) => c.processing_status === "failed" || c.retry_eligible || PENDING_STATUSES.has(c.status));
  const canCall = hasPermission(session.permissions, "calls:initiate");
  const filterSuffix = `${statusFilter ? `&status=${encodeURIComponent(statusFilter)}` : ""}${dateFilter ? `&date=${encodeURIComponent(dateFilter)}` : ""}`;

  return (
    <>
      <ModeBanner status={status} canReset={hasPermission(session.permissions, "commitments:verify")} />
      <header className="page-head">
        <div>
          <span className="eyebrow">Voice call operations</span>
          <h1>Calls</h1>
          <p className="lede">
            Every standup call with its provider status, processing result and source. <strong>Live</strong> rows were placed through Bolna;{" "}
            <strong>simulated</strong> rows were run through the same webhook pipeline without dialling; <strong>seeded</strong> rows are demo history.
          </p>
        </div>
        <div className="head-controls no-print">
          <SyncCallsButton />
        </div>
      </header>

      <div className="dash-grid">
        <div className="dash-col">
          <FilterLinkTabs
            label="Filter by source"
            items={SOURCES.map((s) => ({
              id: s,
              href: `/calls?source=${s}${filterSuffix}`,
              label: s === "all" ? "All" : SOURCE_LABEL[s],
              count: s === "all" ? calls.length : bySource.get(s) ?? 0,
              active: s === source,
            }))}
          />
          {statusFilter || dateFilter ? (
            <div className="callout-dashed" style={{ marginBottom: 16 }}>
              Showing {statusFilter ? `${formatLabel(statusFilter).toLowerCase()} ` : ""}calls
              {dateFilter ? ` for ${formatShortDate(dateFilter)}` : ""}.{" "}
              <Link href="/calls">Show all calls</Link>
            </div>
          ) : null}
          <section className="panel">
            {shown.length === 0 ? (
              <div className="empty-box">No calls here yet.</div>
            ) : (
              <DataTableContainer
                label="Standup calls"
                columns={[
                  { label: "Call" },
                  { label: "Engineer" },
                  { label: "Source" },
                  { label: "Status" },
                  { label: "Processing" },
                  { label: "Duration" },
                  { label: "Day" },
                  { label: "Execution id" },
                  { label: "Actions" },
                ]}
              >
                {shown.slice(0, 120).map((c) => {
                  const isOwnCall = c.employee_name.toLowerCase() === session.name.toLowerCase();
                  const canCancel = !TERMINAL_STATUSES.has(c.status) && (canCall || isOwnCall);
                  const canRetry = Boolean(c.retry_eligible) && canCall;
                  const showFallback = !c.update_id && FALLBACK_STATUSES.has(c.status);
                  return (
                    <tr key={c.id}>
                      <td className="mono">
                        <ActionLink
                          variant="meta"
                          href={`/calls/${c.id}`}
                          srContext={`call with ${c.employee_name} on ${formatShortDate(c.call_date)}`}
                        >
                          #{c.id}
                        </ActionLink>
                      </td>
                      <td className="cell-name">{c.employee_name}</td>
                      <td><span className="source-badge" data-source={c.source}>{SOURCE_LABEL[c.source] ?? c.source}</span></td>
                      <td>
                        <Tag tone={callTone(c.status)}>{formatLabel(c.status)}</Tag>
                        {c.retry_eligible ? <span className="explain">retry eligible</span> : null}
                        {c.error ? <span className="explain">{c.error}</span> : null}
                      </td>
                      <td>
                        {c.processing_status === "failed" ? <Tag tone="neg">Failed</Tag> : <span className="cell-muted">{formatLabel(c.processing_status)}</span>}
                        {c.update_id ? <span className="explain">update #{c.update_id}</span> : null}
                        {c.processing_error ? <span className="explain">{c.processing_error}</span> : null}
                      </td>
                      <td className="mono">{c.duration_seconds != null ? `${Math.round(c.duration_seconds)}s` : "–"}</td>
                      <td className="mono">{formatShortDate(c.call_date)}</td>
                      <td className="mono cell-muted" title={c.last_synced_at ? `last synced ${formatStamp(c.last_synced_at)}` : undefined}>
                        {c.execution_id}
                      </td>
                      <td>
                        <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "flex-start" }}>
                          {canRetry ? (
                            <RetryCallButton
                              employeeId={c.employee_id}
                              employeeName={c.employee_name}
                              compact
                            />
                          ) : null}
                          {canCancel ? <CancelCallButton callId={c.id} compact /> : null}
                          {showFallback ? (
                            <Link href={`/calls/${c.id}#text-fallback`} className="btn-ghost btn-sm">
                              Text standup
                            </Link>
                          ) : null}
                          {!canRetry && !canCancel && !showFallback ? <span className="cell-muted">–</span> : null}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </DataTableContainer>
            )}
          </section>
        </div>
        <div className="dash-col">
          {status?.is_demo && canCall ? (
            <section className="panel">
              <div className="panel-head">
                <h2>Simulate a standup call</h2>
                <span className="source-badge" data-source="simulated">simulated</span>
              </div>
              <SimulateCallPanel scenarios={status.scenarios} employeeIds={Object.fromEntries(employees.map((e) => [e.name, e.id]))} />
            </section>
          ) : null}
          <section className="panel">
            <div className="panel-head">
              <h2>Needs a look</h2>
              <span className="count">{attention.length}</span>
            </div>
            {attention.length === 0 ? (
              <div className="empty-box">No pending, failed or retryable calls.</div>
            ) : (
              <ul className="side-list">
                {attention.slice(0, 10).map((c) => {
                  const canRetry = Boolean(c.retry_eligible) && canCall;
                  return (
                    <li key={c.id}>
                      <div className="side-row">
                        <div>
                          <ActionLink href={`/calls/${c.id}`} variant="meta" className="side-title" selfDescribing>
                            #{c.id} · {c.employee_name}
                          </ActionLink>
                          <span className="side-sub">{formatLabel(c.status)} · {formatLabel(c.processing_status)}{c.retry_eligible ? " · retry eligible" : ""}</span>
                        </div>
                        {canRetry ? (
                          <RetryCallButton
                            employeeId={c.employee_id}
                            employeeName={c.employee_name}
                            compact
                          />
                        ) : null}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
          <section className="panel">
            <div className="panel-head"><h2>How a call becomes an update</h2></div>
            <ol className="trace">
              <li><span>Consent, skip-today and calling-window guards run before any request.</span></li>
              <li><span>Bolna calls with the engineer&apos;s open commitments and teammates&apos; asks as context.</span></li>
              <li><span>Webhooks arrive per status. Each is authenticated (secret header or HMAC, optional IP allowlist) and deduplicated.</span></li>
              <li><span>On <code>completed</code> the execution is re-fetched from Bolna when a key is set; the transcript is redacted and stored.</span></li>
              <li><span>Extraction (Bolna fields, then rules), commitment matching, promises. Missed webhooks are recovered with Sync.</span></li>
            </ol>
          </section>
        </div>
      </div>
    </>
  );
}
