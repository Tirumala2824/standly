import Link from "next/link";
import { notFound } from "next/navigation";
import AccessRestricted from "@/components/AccessRestricted";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatLabel, formatShortDate, formatStamp } from "@/lib/brief";
import { Tag, callTone } from "@/components/Tags";
import type { CallRecord, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = { params: { id: string } };

export default async function CallViewPage({ params }: Props) {
  const { session, cookieHeader } = await requireSession(`/calls/${params.id}`);
  const callId = Number(params.id);
  if (!Number.isFinite(callId)) notFound();

  let call: CallRecord;
  try {
    call = await getJSON<CallRecord>(`/api/calls/${callId}`, cookieHeader);
  } catch (err) {
    const msg = err instanceof Error ? err.message : "";
    if (msg.includes("403")) {
      return (
        <AccessRestricted
          roleLabel={session.roleLabel}
          missingPermission="calls:read_all"
          resource={`Call #${callId}`}
        />
      );
    }
    notFound();
  }

  const updates = await getJSON<UpdateRow[]>("/api/updates", cookieHeader).catch(() => [] as UpdateRow[]);
  const extracted = updates.find((u) => u.call_id === call.id) ?? null;

  return (
    <div className="stack-lg">
      <div>
        <Link href="/calls" className="back-pill">
          ← All calls
        </Link>
      </div>

      <header className="hero-panel">
        <div className="page-meta">
          <span className="mono">Call #{call.id}</span>
          <Tag tone={callTone(call.status)}>{formatLabel(call.status)}</Tag>
          <span className="mono">{formatStamp(call.created_at)}</span>
        </div>
        <h1>{call.employee_name}</h1>
        {call.execution_id ? <div className="cell-sub">Bolna execution {call.execution_id}</div> : null}
      </header>

      <div className="call-split">
        <section className="panel">
          <h2>Transcript</h2>
          {call.transcript ? (
            <pre className="transcript-pre">{call.transcript}</pre>
          ) : (
            <div className="callout-dashed">
              <strong>No transcript stored for this call</strong>
              {extracted ? (
                <p style={{ margin: "8px 0 0" }}>
                  The structured update #{extracted.id} from {formatShortDate(extracted.update_date)} is shown beside this panel.
                </p>
              ) : null}
            </div>
          )}
        </section>

        <section className="panel">
          <h2>Extracted update</h2>
          {!extracted ? (
            <div className="empty-box">No update linked to call #{call.id}</div>
          ) : (
            <dl className="kv-list">
              <div>
                <dt>Update</dt>
                <dd className="mono">
                  #{extracted.id} · {formatShortDate(extracted.update_date)}
                </dd>
              </div>
              {extracted.yesterday_update && (
                <div>
                  <dt>Yesterday</dt>
                  <dd>{extracted.yesterday_update}</dd>
                </div>
              )}
              <div>
                <dt>Commitment status</dt>
                <dd>
                  <Tag>{formatLabel(extracted.previous_commitment_status)}</Tag>
                </dd>
              </div>
              {extracted.today_plan && (
                <div>
                  <dt>Today</dt>
                  <dd>{extracted.today_plan}</dd>
                </div>
              )}
              <div>
                <dt>Blockers</dt>
                <dd>{extracted.blockers.length > 0 ? extracted.blockers.join("; ") : "None"}</dd>
              </div>
              {extracted.dependencies.length > 0 && (
                <div>
                  <dt>Dependencies</dt>
                  <dd>{extracted.dependencies.join("; ")}</dd>
                </div>
              )}
              {extracted.uncertain_dependencies.length > 0 && (
                <div>
                  <dt>Uncertain</dt>
                  <dd>{extracted.uncertain_dependencies.join("; ")}</dd>
                </div>
              )}
              <div>
                <dt>Method</dt>
                <dd>{formatLabel(extracted.extraction_method)}</dd>
              </div>
            </dl>
          )}
        </section>
      </div>
    </div>
  );
}
