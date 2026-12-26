"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { errorText, postJSON } from "@/lib/api";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

type SyncResp = {
  synced: number;
  updated: number;
};

export default function SyncCallsButton() {
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

  return (
    <div className="form-actions">
      <button
        type="button"
        className="btn-ink"
        disabled={busy}
        onClick={async () => {
          setBusy(true);
          setMsg(null);
          try {
            const res = await postJSON<SyncResp>("/api/calls/sync");
            if (res.ok) {
              const d = res.data as SyncResp;
              setMsg({ kind: "ok", text: `Synced ${d.synced} · ${d.updated} updated` });
              router.refresh();
            } else {
              setMsg({ kind: "err", text: errorText(res.data, "Sync failed") });
            }
          } catch {
            setMsg({ kind: "err", text: "Sync failed" });
          } finally {
            setBusy(false);
          }
        }}
      >
        {busy ? "Syncing…" : "Sync calls from Bolna"}
      </button>
      <StatusMessage as="span" message={msg} />
    </div>
  );
}
