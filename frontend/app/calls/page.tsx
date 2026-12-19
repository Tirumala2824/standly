import Link from "next/link";
import CallsExplorer from "@/components/CallsExplorer";
import { getJSON } from "@/lib/api";
import type { CallRecord } from "@/lib/types";

export const dynamic = "force-dynamic";

export default async function CallsIndexPage() {
  const calls = await getJSON<CallRecord[]>("/api/calls");

  return (
    <div className="stack-lg">
      <div className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">{calls.length} recorded</span>
        </div>
        <h1>Calls</h1>
        <p>
          Browse call outcomes and open any record to inspect its extracted update and transcript status.
        </p>
      </div>

      {calls.length === 0 ? (
        <div className="empty-box">
          0 calls logged. Start one from <Link href="/team">Team</Link>.
        </div>
      ) : (
        <CallsExplorer calls={calls} />
      )}
    </div>
  );
}
