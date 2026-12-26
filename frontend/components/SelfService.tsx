"use client";

import { useRouter } from "next/navigation";
import { useId, useState, useTransition } from "react";
import { errorText, patchJSON, postJSON } from "@/lib/api";
import { COMMON_REGION_OPTIONS } from "@/lib/regions";
import TextCheckInForm from "./TextCheckInForm";

/** Engineer-side controls: skip today, withdraw/give consent, region preference, export, request deletion, and text standup check-in. */
export default function SelfService({
  consent,
  skipping,
  regionCode = null,
}: {
  consent: boolean;
  skipping: boolean;
  regionCode?: string | null;
}) {
  const router = useRouter();
  const regionInputId = useId();
  const regionListId = useId();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const [regionInput, setRegionInput] = useState(regionCode ?? "");

  const run = (path: string, body: unknown, ok: string) =>
    start(async () => {
      const res = await postJSON(path, body);
      setMsg(res.ok ? { kind: "ok", text: ok } : { kind: "err", text: errorText(res.data, "Failed") });
      router.refresh();
    });

  const saveRegion = (nextCode: string | null) =>
    start(async () => {
      const res = await patchJSON<{ region_code: string | null }>("/api/me/region", {
        region_code: nextCode,
      });
      if (res.ok) {
        const saved = "region_code" in res.data ? res.data.region_code : nextCode;
        setRegionInput(saved ?? "");
        setMsg({
          kind: "ok",
          text: saved ? `Region updated to ${saved}` : "Region cleared",
        });
        router.refresh();
      } else {
        setMsg({ kind: "err", text: errorText(res.data, "Failed to update region") });
      }
    });

  const handleRegionSubmit = (ev: React.FormEvent<HTMLFormElement>) => {
    ev.preventDefault();
    const normalized = regionInput.trim().toUpperCase();
    saveRegion(normalized || null);
  };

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

      <form
        className="region-pref-form"
        onSubmit={handleRegionSubmit}
        aria-label="Office or country region preference"
      >
        <label className="field-label" htmlFor={regionInputId}>
          Region code (optional)
        </label>
        <div className="region-pref-controls">
          <input
            id={regionInputId}
            name="region_code"
            list={regionListId}
            value={regionInput}
            onChange={(ev) => setRegionInput(ev.target.value)}
            placeholder="e.g. IN, US, GB-LON"
            autoComplete="off"
            aria-label="Region code (ISO 3166-1 alpha-2 or office code)"
          />
          <datalist id={regionListId}>
            {COMMON_REGION_OPTIONS.map((opt) => (
              <option key={opt.code} value={opt.code}>
                {opt.label}
              </option>
            ))}
          </datalist>
          <button type="submit" className="btn-ghost btn-sm" disabled={pending}>
            {pending ? "Saving…" : "Save region"}
          </button>
          {regionCode ? (
            <button
              type="button"
              className="btn-ghost btn-sm"
              disabled={pending}
              onClick={() => saveRegion(null)}
            >
              Clear region
            </button>
          ) : null}
        </div>
      </form>

      {msg && <div className={`msg ${msg.kind}`} role="status">{msg.text}</div>}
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
