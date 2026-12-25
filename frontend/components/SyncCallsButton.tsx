"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { errorText, postJSON } from "@/lib/api";

type SyncResp = {
  synced: number;
  updated: number;
};

export default function SyncCallsButton() {
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);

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
              setMsg(`Synced ${d.synced} · ${d.updated} updated`);
              router.refresh();
            } else {
              setMsg(errorText(res.data, "Sync failed"));
            }
          } catch {
            setMsg("Sync failed");
          } finally {
            setBusy(false);
          }
        }}
      >
        {busy ? "Syncing…" : "Sync calls from Bolna"}
      </button>
      {msg && <span className="cell-muted">{msg}</span>}
    </div>
  );
}
