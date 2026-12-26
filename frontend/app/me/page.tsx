import type { Metadata } from "next";
import ActionLink from "@/components/ActionLink";
import SelfService from "@/components/SelfService";
import SessionManager from "@/components/SessionManager";
import { Tag, commitmentTone } from "@/components/Tags";
import UpdateCorrectionForm from "@/components/UpdateCorrectionForm";
import { ApiError, getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatLabel, formatShortDate, formatStamp } from "@/lib/brief";
import type { SelfRecordResponse, SessionView } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "My Standup",
};

export default async function MyStandlyPage() {
  const { cookieHeader } = await requireSession("/me");
  const sessionsData = await getJSONOr<{ sessions: SessionView[] }>("/api/auth/sessions", cookieHeader, {
    sessions: [],
  });
  let rec: SelfRecordResponse;
  try {
    rec = await getJSON<SelfRecordResponse>("/api/me", cookieHeader);
  } catch (err) {
    if (err instanceof ApiError && err.status === 404) {
      return (
        <div className="stack-lg">
          <header className="page-head">
            <div>
              <span className="eyebrow">My Standly</span>
              <h1>Account & security</h1>
              <p className="lede">
                This account is not linked to an engineer standup record. You can still manage your active sessions and
                passcode below.
              </p>
            </div>
          </header>
          <SessionManager sessions={sessionsData.sessions} />
        </div>
      );
    }
    throw err;
  }
  const e = rec.employee;
  const open = rec.commitments.filter((c) => c.effective_status !== "reported_done");

  return (
    <div className="stack-lg">
      <header className="page-head">
        <div>
          <span className="eyebrow">My Standly</span>
          <h1>What Standly knows about your work</h1>
          <p className="lede">
            Everything stored from your calls, in one place. Correct anything that is wrong. Standly never rates you:{" "}
            {rec.never_stored.join(", ")} are never stored.
          </p>
        </div>
      </header>

      <section className="panel">
        <div className="panel-head"><h2>Calling preferences</h2></div>
        <dl className="field-grid">
          <dt>Calls</dt>
          <dd>
            {e.consent ? <Tag tone="pos">Allowed</Tag> : <Tag tone="neg">Stopped</Tag>}
            {e.skipping_today ? " · skipping today" : ""}
            {e.out_of_office_today ? " · out of office today" : ""}
          </dd>
          <dt>Window</dt>
          <dd className="mono">{e.calling_window_start}–{e.calling_window_end} · {e.timezone}</dd>
          <dt>Language</dt>
          <dd>{e.language}</dd>
          {e.ooo_start_date && e.ooo_end_date ? (
            <>
              <dt>Out of office</dt>
              <dd className="mono">{e.ooo_start_date} to {e.ooo_end_date}</dd>
            </>
          ) : null}
        </dl>
        <SelfService
          consent={e.consent}
          skipping={e.skipping_today}
          callingWindowStart={e.calling_window_start}
          callingWindowEnd={e.calling_window_end}
          timezone={e.timezone}
          language={e.language}
          oooStartDate={e.ooo_start_date ?? null}
          oooEndDate={e.ooo_end_date ?? null}
          outOfOfficeToday={e.out_of_office_today}
        />
      </section>

      <div className="call-split">
        <section className="panel">
          <div className="panel-head"><h2>Your open commitments</h2><span className="count">{open.length}</span></div>
          {open.length === 0 ? <div className="empty-box">Nothing open.</div> : (
            <ul className="side-list">
              {open.map((c) => (
                <li key={c.id}>
                  <span className="side-title">{c.description}</span>
                  <span className="side-sub"><Tag tone={commitmentTone(c.effective_status)}>{formatLabel(c.effective_status)}</Tag>{c.blocker ? ` · “${c.blocker}”` : ""}</span>
                </li>
              ))}
            </ul>
          )}
          {rec.promises.length ? (
            <>
              <h3 style={{ fontSize: 14, margin: "16px 0 8px" }}>Promises</h3>
              <ul className="history-list">
                {rec.promises.map((p) => (
                  <li key={p.id}>{p.owner_name} → {p.beneficiary_name}: {p.subject} ({p.due_time ?? ""} {formatShortDate(p.due_date)})</li>
                ))}
              </ul>
            </>
          ) : null}
        </section>
        <section className="panel">
          <div className="panel-head"><h2>Who viewed your transcripts</h2><span className="count">{rec.transcript_views.length}</span></div>
          {rec.transcript_views.length === 0 ? <div className="empty-box">Nobody has opened a transcript of your calls.</div> : (
            <ul className="history-list">
              {rec.transcript_views.map((v, i) => (
                <li key={i}>{v.actor} · call #{v.call_id} · {formatStamp(v.created_at)}</li>
              ))}
            </ul>
          )}
        </section>
      </div>

      <section className="panel">
        <div className="panel-head"><h2>Your updates</h2><span className="count">{rec.updates.length}</span></div>
        {rec.updates.length === 0 ? <div className="empty-box">No updates yet.</div> : (
          <ul className="side-list">
            {rec.updates.map((u) => (
              <li key={u.id}>
                <div className="side-row">
                  <div>
                    <span className="side-title">{formatShortDate(u.update_date)} · update #{u.id}{u.corrected ? " · corrected" : ""}</span>
                    <span className="side-sub">{u.yesterday_update ?? ""} {u.today_plan ? `Plan: ${u.today_plan}` : ""}</span>
                    {u.blockers.length ? <span className="side-sub">Blockers: {u.blockers.join("; ")}</span> : null}
                  </div>
                  {u.call_id ? (
                    <ActionLink
                      variant="muted"
                      arrow="right"
                      href={`/calls/${u.call_id}`}
                      srContext={`for update #${u.id} on ${formatShortDate(u.update_date)}`}
                    >
                      Call
                    </ActionLink>
                  ) : null}
                </div>
                <div style={{ marginTop: 8 }}><UpdateCorrectionForm update={u} /></div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <SessionManager sessions={sessionsData.sessions} />
    </div>
  );
}
