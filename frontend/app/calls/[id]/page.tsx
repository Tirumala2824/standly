import Link from "next/link";
import { notFound } from "next/navigation";
import AccessRestricted from "@/components/AccessRestricted";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { formatEnum, formatShortDate } from "@/lib/brief";
import { buildAuthorizedDirectory, hasPermission, loadPolicy } from "@/lib/rbac";
import type { CallRecord, Employee, UpdateRow } from "@/lib/types";

export const dynamic = "force-dynamic";

type Props = { params: { id: string } };

export default async function CallViewPage({ params }: Props) {
  const session = requireSession(`/calls/${params.id}`);
  const callId = Number(params.id);
  if (!Number.isFinite(callId)) notFound();

  const policy = loadPolicy();
  const [calls, updates, employees] = await Promise.all([
    getJSON<CallRecord[]>("/api/calls"),
    getJSON<UpdateRow[]>("/api/updates"),
    getJSON<Employee[]>("/api/employees"),
  ]);

  const call = calls.find((c) => c.id === callId);
  if (!call) notFound();

  const dir = buildAuthorizedDirectory(
    policy,
    { name: session.name, team: session.team, roleId: session.roleId },
    employees
  );
  const canAll = hasPermission(session.role, "calls:read_all");
  const allowedNames = new Set(dir.visibleUsers.map((u) => u.name.toLowerCase()));
  if (!canAll && !allowedNames.has(call.employee_name.toLowerCase())) {
    return (
      <AccessRestricted
        roleLabel={session.role.label}
        missingPermission="calls:read_all"
        resource={`Call #${call.id}`}
      />
    );
  }

  const extracted = updates.find((u) => u.call_id === call.id) ?? null;

  return (
    <div className="stack-lg">
      <div>
        <Link href="/calls" className="back-pill">
          ← All calls
        </Link>
      </div>

      <header className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">#{call.id}</span>
          <span className={`sticker${call.status === "completed" ? " mint" : " sun"}`}>{call.status}</span>
          {call.execution_id ? <span className="sticker">{call.execution_id}</span> : null}
        </div>
        <h1>{call.employee_name}</h1>
        <p className="mono" style={{ fontSize: 13 }}>{call.created_at}</p>
      </header>

      <div className="call-split">
        <section className="panel">
          <h2>Transcript</h2>
          {call.transcript ? (
            <pre className="transcript-pre">{call.transcript}</pre>
          ) : (
            <div className="callout-dashed">
              <strong>
                {call.has_transcript
                  ? "Transcript stored on server — not returned by GET /api/calls."
                  : "No raw audio transcript stored for this call."}
              </strong>
              {extracted ? (
                <p style={{ margin: "8px 0 0" }}>
                  Structured extraction from update #{extracted.id} ({formatShortDate(extracted.update_date)}) is shown beside this panel.
                </p>
              ) : null}
            </div>
          )}
        </section>

        <section className="panel">
          <h2>Extracted update</h2>
          {!extracted ? (
            <div className="empty-box">No update linked to call #{call.id}.</div>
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
                  <span className="sticker">{formatEnum(extracted.previous_commitment_status)}</span>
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
                <dd>
                  {extracted.blockers.length > 0 ? extracted.blockers.join("; ") : "None"}
                </dd>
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
                <dd className="mono">{extracted.extraction_method}</dd>
              </div>
            </dl>
          )}
        </section>
      </div>
    </div>
  );
}
