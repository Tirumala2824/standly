import Link from "next/link";
import { notFound } from "next/navigation";
import { getJSON } from "@/lib/api";
import { formatShortDate } from "@/lib/brief";
import type { CallRecord, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = { params: { id: string } };

export default async function CallViewPage({ params }: Props) {
  const callId = Number(params.id);
  if (!Number.isFinite(callId)) {
    notFound();
  }

  const [calls, updates] = await Promise.all([
    getJSON<CallRecord[]>("/api/calls"),
    getJSON<UpdateRow[]>("/api/updates"),
  ]);

  const call = calls.find((c) => c.id === callId);
  if (!call) {
    notFound();
  }

  const extracted = updates.find((u) => u.call_id === call.id) ?? null;

  return (
    <div className="item-page">
      <Link href="/team" className="back-link">
        ← Back to team &amp; calls
      </Link>

      <header className="item-hero">
        <div className="eyebrow">
          Call #{call.id} · {call.status} · {call.execution_id ?? "local"}
        </div>
        <h1>{call.employee_name}</h1>
        <p className="mono" style={{ fontSize: 13 }}>
          Logged {call.created_at} · Read-only record
        </p>
      </header>

      <div className="call-grid">
        <section className="panel" aria-label="Call transcript">
          <h2>Transcript (read-only)</h2>
          {call.transcript ? (
            <pre className="transcript-box">{call.transcript}</pre>
          ) : (
            <div className="fallback-callout">
              <strong>
                {call.has_transcript
                  ? "Transcript stored on server, not returned by current GET /api/calls endpoint."
                  : "No raw audio transcript was recorded for this call."}
              </strong>
              <p style={{ margin: "8px 0 0", fontSize: 13 }}>
                Seeded demo calls store structured Scrum fields without audio transcripts. The extracted update on the right shows the exact record linked to call #{call.id}.
              </p>
            </div>
          )}
        </section>

        <section className="panel" aria-label="Extracted update">
          <h2>Extracted update</h2>
          {!extracted ? (
            <div className="empty">No structured update linked to call #{call.id}.</div>
          ) : (
            <dl className="field-list">
              <div>
                <dt>Update ID &amp; Date</dt>
                <dd className="mono">
                  #{extracted.id} · {formatShortDate(extracted.update_date)}
                </dd>
              </div>
              <div>
                <dt>Yesterday</dt>
                <dd>{extracted.yesterday_update ?? "—"}</dd>
              </div>
              <div>
                <dt>Previous commitment status (reported)</dt>
                <dd className="mono">{extracted.previous_commitment_status.replace("_", " ")}</dd>
              </div>
              <div>
                <dt>Today&apos;s plan</dt>
                <dd>{extracted.today_plan ?? "—"}</dd>
              </div>
              <div>
                <dt>Blockers</dt>
                <dd>{extracted.blockers.length > 0 ? extracted.blockers.join("; ") : "None reported"}</dd>
              </div>
              <div>
                <dt>Dependencies</dt>
                <dd>{extracted.dependencies.length > 0 ? extracted.dependencies.join("; ") : "None reported"}</dd>
              </div>
              {extracted.uncertain_dependencies.length > 0 && (
                <div>
                  <dt>Uncertain mentions</dt>
                  <dd>{extracted.uncertain_dependencies.join("; ")}</dd>
                </div>
              )}
              <div>
                <dt>Extraction method</dt>
                <dd className="mono">{extracted.extraction_method}</dd>
              </div>
            </dl>
          )}
        </section>
      </div>
    </div>
  );
}
