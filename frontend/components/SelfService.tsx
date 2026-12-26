"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";
import TextCheckInForm from "./TextCheckInForm";

/** Engineer-side controls: skip today, withdraw/give consent, export, request deletion, and text standup check-in. */
export default function SelfService({ consent, skipping }: { consent: boolean; skipping: boolean }) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

  const run = (path: string, body: unknown, ok: string) =>
    start(async () => {
      const res = await postJSON(path, body);
      setMsg(res.ok ? { kind: "ok", text: ok } : { kind: "err", text: errorText(res.data, "Failed") });
      router.refresh();
    });

  return (
    <div>
      <div className="side-actions">
        <button type="button" className="btn-ghost btn-sm" disabled={pending || skipping} onClick={() => run("/api/me/skip-today", undefined, "No call today")}>
          {skipping ? "Skipping today" : "Skip today's call"}
        </button>
        {consent ? (
          <button type="button" className="btn-ghost btn-sm" disabled={pending}
            onClick={() => window.confirm("Stop Standly calls? You can turn them back on any time.") && run("/api/me/consent", { consent: false }, "Calls stopped")}>
            Stop calling me
          </button>
        ) : (
          <button type="button" className="btn-ink btn-sm" disabled={pending} onClick={() => run("/api/me/consent", { consent: true }, "Calls allowed")}>
            Allow calls
          </button>
        )}
        <a className="btn-ghost btn-sm" href="/api/me/export" download="my-standly-data.json">Export my data</a>
        <button type="button" className="btn-ghost btn-sm" disabled={pending}
          onClick={() => window.confirm("Ask an administrator to delete your Standly data?") && run("/api/me/deletion-request", undefined, "Deletion requested. An admin will action it.")}>
          Request deletion
        </button>
      </div>
      <StatusMessage message={msg} />
      <div id="text-checkin" style={{ marginTop: 16, paddingTop: 16, borderTop: "1px solid var(--line)" }}>
        <h3 style={{ fontSize: 14, margin: "0 0 4px" }}>Text standup fallback</h3>
        <p className="cell-muted" style={{ margin: "0 0 8px", fontSize: 13 }}>
          Missed or cancelled your voice call? Submit today&apos;s standup directly in text.
        </p>
        <TextCheckInForm heading="Submit text standup" />
      </div>
    </div>
  );
}
