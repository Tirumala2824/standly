import Link from "next/link";
import AccessRestricted from "@/components/AccessRestricted";
import CallsExplorer from "@/components/CallsExplorer";
import SyncCallsButton from "@/components/SyncCallsButton";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type VoiceStatus } from "@/lib/rbac";
import type { CallRecord } from "@/lib/types";

export const dynamic = "force-dynamic";

export default async function CallsIndexPage() {
  const { session, cookieHeader } = await requireSession("/calls");
  const canAll = hasPermission(session.permissions, "calls:read_all");
  const canOwn = hasPermission(session.permissions, "calls:read_own");

  if (!canAll && !canOwn) {
    return (
      <AccessRestricted
        roleLabel={session.roleLabel}
        missingPermission="calls:read_all | calls:read_own"
        resource="Calls"
      />
    );
  }

  const [calls, voiceStatus] = await Promise.all([
    getJSON<CallRecord[]>("/api/calls", cookieHeader),
    getJSON<VoiceStatus>("/api/voice/status", cookieHeader),
  ]);

  return (
    <div className="stack-lg">
      <div className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">{calls.length} visible</span>
          <span className="sticker" style={{ background: session.roleTone }}>
            {session.roleLabel}
          </span>
          <span className={`sticker${voiceStatus.mode === "live" ? " mint" : " sun"}`}>
            {voiceStatus.provider} · {voiceStatus.mode.replace("_", " ")}
          </span>
        </div>
        <h1>Calls</h1>
        <p style={{ marginBottom: 14 }}>
          Backend-filtered call records routed through FastAPI and Bolna. Open any record to inspect its transcript and extracted update.
        </p>
        <SyncCallsButton />
      </div>

      {calls.length === 0 ? (
        <div className="empty-box">
          0 permitted calls. Open <Link href="/team">Directory</Link>.
        </div>
      ) : (
        <CallsExplorer calls={calls} />
      )}
    </div>
  );
}
