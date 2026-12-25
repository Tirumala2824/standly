import Link from "next/link";
import AccessRestricted from "@/components/AccessRestricted";
import CallsExplorer from "@/components/CallsExplorer";
import SyncCallsButton from "@/components/SyncCallsButton";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type VoiceStatus } from "@/lib/rbac";
import type { CallRecord } from "@/lib/types";
import { Tag } from "@/components/Tags";
import { capitalize } from "@/lib/brief";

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
        <div className="page-meta">
          <span>
            <span className="mono">{calls.length}</span> call{calls.length === 1 ? "" : "s"} you can see
          </span>
          <Tag tone={voiceStatus.mode === "live" ? "pos" : "warn"}>
            {capitalize(voiceStatus.provider)} · {voiceStatus.mode.replace("_", " ")}
          </Tag>
        </div>
        <h1>Calls</h1>
        <p>Every standup call you can see, with its transcript and the update Standly took from it</p>
        <div className="hero-actions">
          <SyncCallsButton />
        </div>
      </div>

      {calls.length === 0 ? (
        <div className="empty-box">
          No calls you can see yet. Start one from the <Link href="/team">Team</Link> page
        </div>
      ) : (
        <CallsExplorer calls={calls} />
      )}
    </div>
  );
}
