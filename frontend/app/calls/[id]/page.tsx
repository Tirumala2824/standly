import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import AccessRestricted from "@/components/AccessRestricted";
import ActionLink from "@/components/ActionLink";
import CancelCallButton from "@/components/CancelCallButton";
import RetryCallButton from "@/components/RetryCallButton";
import { Tag, callTone } from "@/components/Tags";
import TextCheckInForm from "@/components/TextCheckInForm";
import UpdateCorrectionForm from "@/components/UpdateCorrectionForm";
import { ApiError, getJSON } from "@/lib/api";
import { getCookieHeader, getSessionFromBackend, requireSession } from "@/lib/auth";
import { formatLabel, formatShortDate, formatStamp } from "@/lib/brief";
import { SOURCE_LABEL } from "@/lib/labels";
import { hasPermission } from "@/lib/rbac";
import { getAppContext } from "@/lib/server";
import type { CallDetail } from "@/lib/types";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  const { id } = await params;
  const callId = Number(id);
  if (!Number.isFinite(callId)) {
    return { title: "Call Details" };
  }
  const session = await getSessionFromBackend();
  if (!session) {
    return { title: "Call Details" };
  }
  try {
    const cookieHeader = await getCookieHeader();
    const call = await getJSON<CallDetail>(`/api/calls/${callId}`, cookieHeader);
    return { title: `Call #${call.id} — ${call.employee_name}` };
  } catch {
    return { title: "Call Details" };
  }
}

const METHOD: Record<string, string> = {
  bolna: "Bolna post-call extraction, validated against the schema and rule 2",
  llm: "LLM extraction, validated against the schema and rule 2",
  rules: "Deterministic rules (offline fallback)",
  seed: "Seeded demo history",
  text_checkin: "Engineer text standup check-in",
};

const TERMINAL_STATUSES = new Set(["completed", "failed", "no_answer", "busy", "no_response", "cancelled"]);
const FALLBACK_STATUSES = new Set(["failed", "no_answer", "busy", "no_response", "cancelled", "dry_run"]);
const RETRY_ELIGIBLE_STATUSES = new Set(["failed", "no_answer", "busy", "no_response"]);

function Turns({ transcript }: { transcript: string }) {
  const turns = transcript.split("\n").filter((l) => l.trim());
  return (
    <div className="transcript">
      {turns.map((line, i) => {
        const m = line.match(/^\s*(assistant|user|agent|employee)\s*:\s*(.*)$/i);
        const speaker = m ? (m[1].toLowerCase() === "user" || m[1].toLowerCase() === "employee" ? "user" : "assistant") : "user";
        return (
          <p key={i} data-speaker={speaker}>
            <span className="who">{speaker === "user" ? "Engineer" : "Standly agent"}</span>
            {m ? m[2] : line}
          </p>
        );
      })}
    </div>
  );
}

function List({ items, tone }: { items: string[]; tone?: "neg" | "warn" }) {
  if (items.length === 0) return <span className="cell-muted">None</span>;
  return (
    <span className="chips">
      {items.map((t, i) => (
        <span key={i} className="chip" data-tone={tone}>{t}</span>
      ))}
    </span>
  );
}

export default async function ConversationPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const { session, cookieHeader } = await requireSession(`/calls/${id}`);
  const callId = Number(id);
  if (!Number.isFinite(callId)) notFound();

  let call: CallDetail;
  let today: string;
  try {
    const [fetchedCall, appCtx] = await Promise.all([
      getJSON<CallDetail>(`/api/calls/${callId}`, cookieHeader),
      getAppContext(cookieHeader),
    ]);
    call = fetchedCall;
    today = appCtx.today;
  } catch (err) {
    if (err instanceof ApiError && err.status === 403) {
      return <AccessRestricted roleLabel={session.roleLabel} missingPermission="calls:read_all" resource={`Call #${callId}`} />;
    }
    if (err instanceof ApiError && err.status === 404) {
      notFound();
    }
    throw err;
  }
  const u = call.update;
  const own = call.employee_name.toLowerCase() === session.name.toLowerCase();
  const canCall = hasPermission(session.permissions, "calls:initiate");
  const canCorrect = own || hasPermission(session.permissions, "commitments:verify");
  const canCancel = !TERMINAL_STATUSES.has(call.status) && (own || canCall);
  const canRetry =
    canCall &&
    !u &&
    call.call_date === today &&
    RETRY_ELIGIBLE_STATUSES.has(call.status);
  const fallbackEligible = !u && FALLBACK_STATUSES.has(call.status);

  return (
    <div className="stack-lg">
      <div>
        <ActionLink href="/calls" variant="pill" arrow="left" selfDescribing>
          All calls
        </ActionLink>
      </div>

      <header className="page-head">
        <div>
          <span className="eyebrow">
            Call #{call.id} · {formatShortDate(call.call_date)} · <span className="source-badge" data-source={call.source}>{SOURCE_LABEL[call.source]}</span>
          </span>
          <h1>{call.employee_name}</h1>
          <p className="lede">
            {call.source === "simulated"
              ? "Simulated call: an illustrative script sent through the real signed-webhook pipeline. No phone was dialled."
              : call.source === "seed"
              ? "Seeded history: a structured update loaded from the demo seed. There is no recording or transcript."
              : "Live call placed through Bolna."}
          </p>
        </div>
        {canCancel || canRetry ? (
          <div className="head-controls no-print">
            {canRetry ? (
              <RetryCallButton
                employeeId={call.employee_id}
                employeeName={call.employee_name}
              />
            ) : null}
            {canCancel ? <CancelCallButton callId={call.id} /> : null}
          </div>
        ) : null}
      </header>

      <section className="panel">
        <dl className="field-grid">
          <dt>Status</dt>
          <dd><Tag tone={callTone(call.status)}>{formatLabel(call.status)}</Tag> <span className="cell-muted">provider: {call.provider_status ?? "–"}</span></dd>
          <dt>Execution id</dt>
          <dd className="mono">{call.execution_id}</dd>
          <dt>Duration</dt>
          <dd className="mono">{call.duration_seconds != null ? `${Math.round(call.duration_seconds)} s` : "–"}</dd>
          <dt>Processing</dt>
          <dd>{formatLabel(call.processing_status)}{call.processing_error ? ` · ${call.processing_error}` : ""}</dd>
          <dt>Webhook events</dt>
          <dd>
            {call.webhook_events.length === 0 ? (
              <span className="cell-muted">None received{call.last_synced_at ? ` · last synced ${formatStamp(call.last_synced_at)}` : ""}</span>
            ) : (
              <span className="chips">
                {call.webhook_events.map((w) => (
                  <span key={w.event_id} className="chip mono">{w.provider_status} → {w.result ?? "pending"}</span>
                ))}
              </span>
            )}
          </dd>
        </dl>
      </section>

      <div className="call-split">
        <section className="panel" aria-labelledby="tr-h">
          <div className="panel-head">
            <h2 id="tr-h">Transcript</h2>
            <span className="count">redacted · access logged</span>
          </div>
          {call.transcript ? (
            <Turns transcript={call.transcript} />
          ) : (
            <div className="callout-dashed">
              {call.transcript_purged_at
                ? `Transcript deleted on ${formatStamp(call.transcript_purged_at)} under the retention policy. The structured update is kept.`
                : "No transcript stored for this call."}
            </div>
          )}
        </section>

        <section className="panel" aria-labelledby="ex-h">
          <div className="panel-head">
            <h2 id="ex-h">Structured update</h2>
            {u ? <span className="count">#{u.id}{u.corrected ? " · corrected" : ""}</span> : null}
          </div>
          {!u ? (
            <div id="text-fallback">
              <div className="empty-box">
                {call.status === "cancelled"
                  ? "This call was cancelled before a voice standup was recorded."
                  : "No update: nobody spoke, or the call did not complete."}
              </div>
              {canRetry ? (
                <div style={{ marginTop: 12 }}>
                  <RetryCallButton
                    employeeId={call.employee_id}
                    employeeName={call.employee_name}
                  />
                </div>
              ) : null}
              {fallbackEligible ? (
                own ? (
                  <div style={{ marginTop: 12 }}>
                    <p className="cell-muted" style={{ margin: "0 0 8px", fontSize: 13 }}>
                      Submit your standup in text so today&apos;s report stays up to date.
                    </p>
                    <TextCheckInForm callId={call.id} defaultOpen />
                  </div>
                ) : (
                  <p className="cell-muted" style={{ marginTop: 12, fontSize: 13 }}>
                    {call.employee_name} can submit a text standup fallback from{" "}
                    <Link href="/me#text-checkin">My Standly</Link> or this call page.
                  </p>
                )
              ) : null}
            </div>
          ) : (
            <>
              <dl className="field-grid">
                <dt>Yesterday</dt>
                <dd>{u.yesterday_update ?? <span className="cell-muted">Not stated</span>}</dd>
                <dt>Follow-up (overall)</dt>
                <dd><Tag>{formatLabel(u.previous_commitment_status)}</Tag></dd>
                <dt>Today</dt>
                <dd>{u.today_plan ?? <span className="cell-muted">Not stated</span>}</dd>
                <dt>Blockers</dt>
                <dd><List items={u.blockers} tone="neg" /></dd>
                <dt>Dependencies</dt>
                <dd><List items={u.dependencies} tone="warn" /></dd>
                <dt>Uncertain links</dt>
                <dd><List items={u.uncertain_dependencies} /></dd>
                <dt>Expected date</dt>
                <dd>{u.expected_date ? formatShortDate(u.expected_date) : <span className="cell-muted">None</span>}</dd>
                <dt>Extraction</dt>
                <dd>{METHOD[u.extraction_method] ?? u.extraction_method}</dd>
                {u.notes ? (
                  <>
                    <dt>Review notes</dt>
                    <dd>{u.notes}</dd>
                  </>
                ) : null}
              </dl>
              {canCorrect ? <div style={{ marginTop: 16 }}><UpdateCorrectionForm update={u} /></div> : null}
            </>
          )}
        </section>
      </div>

      {u ? (
        <div className="call-split">
          <section className="panel">
            <div className="panel-head"><h2>Commitments this call changed</h2><span className="count">{call.commitment_events?.length ?? 0}</span></div>
            {call.commitment_events?.length ? (
              <ul className="side-list">
                {call.commitment_events.map((e) => (
                  <li key={e.id}>
                    <span className="side-title">{e.description}</span>
                    <span className="side-sub">{formatLabel(e.status)} · {e.note}</span>
                  </li>
                ))}
              </ul>
            ) : (
              <div className="empty-box">No commitment changed.</div>
            )}
          </section>
          <section className="panel">
            <div className="panel-head"><h2>Promises recorded</h2><span className="count">{call.promises?.length ?? 0}</span></div>
            {call.promises?.length ? (
              <ul className="side-list">
                {call.promises.map((p) => (
                  <li key={p.id}>
                    <span className="side-title">To {p.beneficiary_name}: {p.subject}</span>
                    <span className="side-sub">due {p.due_time ? `${p.due_time}, ` : ""}{formatShortDate(p.due_date)} · {p.state}</span>
                  </li>
                ))}
              </ul>
            ) : (
              <div className="empty-box">No ETA given to a teammate on this call.</div>
            )}
            {call.corrections?.length ? (
              <>
                <h3 style={{ fontSize: 14, margin: "16px 0 8px" }}>Corrections</h3>
                <ul className="history-list">
                  {call.corrections.map((c, i) => (
                    <li key={i}><strong>{c.field}</strong> by {c.corrected_by} · {formatStamp(c.created_at)}</li>
                  ))}
                </ul>
              </>
            ) : null}
          </section>
        </div>
      ) : null}
    </div>
  );
}
