"use client";

import { useRouter } from "next/navigation";
import { useMemo, useState, useTransition } from "react";
import { deleteJSON, errorText, patchJSON, postJSON, putJSON } from "@/lib/api";
import { LANGUAGE_OPTIONS, getTimezoneOptions } from "@/lib/timezones";
import TextCheckInForm from "./TextCheckInForm";

type SelfServiceProps = {
  consent: boolean;
  skipping: boolean;
  callingWindowStart: string;
  callingWindowEnd: string;
  timezone: string;
  language: string;
  oooStartDate: string | null;
  oooEndDate: string | null;
  outOfOfficeToday: boolean;
};

/** Engineer-side controls: preferences, reversible skip today, OOO date range, consent, export, deletion, and text check-in. */
export default function SelfService({
  consent,
  skipping,
  callingWindowStart,
  callingWindowEnd,
  timezone,
  language,
  oooStartDate,
  oooEndDate,
  outOfOfficeToday,
}: SelfServiceProps) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const [windowStart, setWindowStart] = useState(callingWindowStart);
  const [windowEnd, setWindowEnd] = useState(callingWindowEnd);
  const [selectedTz, setSelectedTz] = useState(timezone);
  const [selectedLang, setSelectedLang] = useState(language);
  const [prefMsg, setPrefMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const [oooStart, setOooStart] = useState(oooStartDate ?? "");
  const [oooEnd, setOooEnd] = useState(oooEndDate ?? "");
  const [oooMsg, setOooMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const timezoneOptions = useMemo(
    () => getTimezoneOptions([timezone, selectedTz]),
    [timezone, selectedTz]
  );

  const languageOptions = useMemo(() => {
    const hasCurrent = LANGUAGE_OPTIONS.some((opt) => opt.code === selectedLang);
    if (hasCurrent) return LANGUAGE_OPTIONS;
    return [...LANGUAGE_OPTIONS, { code: selectedLang, label: selectedLang }];
  }, [selectedLang]);

  const runPost = (path: string, body: unknown, ok: string) =>
    start(async () => {
      const res = await postJSON(path, body);
      setMsg(res.ok ? { kind: "ok", text: ok } : { kind: "err", text: errorText(res.data, "Failed") });
      router.refresh();
    });

  const runUndoSkip = () =>
    start(async () => {
      const res = await deleteJSON("/api/me/skip-today");
      setMsg(
        res.ok
          ? { kind: "ok", text: "Skip removed — eligible for today's call" }
          : { kind: "err", text: errorText(res.data, "Failed to undo skip") }
      );
      router.refresh();
    });

  function onSavePreferences(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    setPrefMsg(null);
    start(async () => {
      const res = await patchJSON("/api/me/preferences", {
        calling_window_start: windowStart,
        calling_window_end: windowEnd,
        timezone: selectedTz,
        language: selectedLang,
      });
      if (res.ok) {
        setPrefMsg({ kind: "ok", text: "Preferences saved" });
        router.refresh();
      } else {
        setPrefMsg({ kind: "err", text: errorText(res.data, "Could not save preferences") });
      }
    });
  }

  function onSaveOoo(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    setOooMsg(null);
    if (!oooStart || !oooEnd) {
      setOooMsg({ kind: "err", text: "Select both start and end dates" });
      return;
    }
    if (oooEnd < oooStart) {
      setOooMsg({ kind: "err", text: "End date must be on or after start date" });
      return;
    }
    start(async () => {
      const res = await putJSON("/api/me/ooo", {
        ooo_start_date: oooStart,
        ooo_end_date: oooEnd,
      });
      if (res.ok) {
        setOooMsg({ kind: "ok", text: `Out of office saved (${oooStart} to ${oooEnd})` });
        router.refresh();
      } else {
        setOooMsg({ kind: "err", text: errorText(res.data, "Could not save out-of-office dates") });
      }
    });
  }

  function onClearOoo() {
    setOooMsg(null);
    start(async () => {
      const res = await deleteJSON("/api/me/ooo");
      if (res.ok) {
        setOooStart("");
        setOooEnd("");
        setOooMsg({ kind: "ok", text: "Out of office cleared" });
        router.refresh();
      } else {
        setOooMsg({ kind: "err", text: errorText(res.data, "Could not clear out-of-office dates") });
      }
    });
  }

  return (
    <div>
      <div className="side-actions">
        {skipping ? (
          <button type="button" className="btn-ink btn-sm" disabled={pending} onClick={runUndoSkip}>
            Undo skip today
          </button>
        ) : (
          <button
            type="button"
            className="btn-ghost btn-sm"
            disabled={pending}
            onClick={() => runPost("/api/me/skip-today", undefined, "No call today")}
          >
            Skip today&apos;s call
          </button>
        )}
        {consent ? (
          <button
            type="button"
            className="btn-ghost btn-sm"
            disabled={pending}
            onClick={() =>
              window.confirm("Stop Standly calls? You can turn them back on any time.") &&
              runPost("/api/me/consent", { consent: false }, "Calls stopped")
            }
          >
            Stop calling me
          </button>
        ) : (
          <button
            type="button"
            className="btn-ink btn-sm"
            disabled={pending}
            onClick={() => runPost("/api/me/consent", { consent: true }, "Calls allowed")}
          >
            Allow calls
          </button>
        )}
        <a className="btn-ghost btn-sm" href="/api/me/export" download="my-standly-data.json">
          Export my data
        </a>
        <button
          type="button"
          className="btn-ghost btn-sm"
          disabled={pending}
          onClick={() =>
            window.confirm("Ask an administrator to delete your Standly data?") &&
            runPost("/api/me/deletion-request", undefined, "Deletion requested. An admin will action it.")
          }
        >
          Request deletion
        </button>
      </div>
      {msg && (
        <div className={`msg ${msg.kind}`} role="status">
          {msg.text}
        </div>
      )}

      <div id="preferences-form" style={{ marginTop: 16, paddingTop: 16, borderTop: "1px solid var(--line)" }}>
        <h3 style={{ fontSize: 14, margin: "0 0 8px" }}>Edit calling window, timezone &amp; language</h3>
        <form className="form-grid" onSubmit={onSavePreferences}>
          <label className="field-label">
            Window start
            <input
              name="calling_window_start"
              type="time"
              required
              value={windowStart}
              onChange={(e) => setWindowStart(e.target.value)}
            />
          </label>
          <label className="field-label">
            Window end
            <input
              name="calling_window_end"
              type="time"
              required
              value={windowEnd}
              onChange={(e) => setWindowEnd(e.target.value)}
            />
          </label>
          <label className="field-label">
            Timezone
            <select
              name="timezone"
              value={selectedTz}
              onChange={(e) => setSelectedTz(e.target.value)}
            >
              {timezoneOptions.map((tz) => (
                <option key={tz} value={tz}>
                  {tz}
                </option>
              ))}
            </select>
          </label>
          <label className="field-label">
            Language
            <select
              name="language"
              value={selectedLang}
              onChange={(e) => setSelectedLang(e.target.value)}
            >
              {languageOptions.map((opt) => (
                <option key={opt.code} value={opt.code}>
                  {opt.label}
                </option>
              ))}
            </select>
          </label>
          <div>
            <button type="submit" className="btn-ink btn-sm" disabled={pending}>
              {pending ? "Saving…" : "Save preferences"}
            </button>
          </div>
        </form>
        {prefMsg && (
          <div className={`msg ${prefMsg.kind}`} role="status">
            {prefMsg.text}
          </div>
        )}
      </div>

      <div id="ooo-form" style={{ marginTop: 16, paddingTop: 16, borderTop: "1px solid var(--line)" }}>
        <h3 style={{ fontSize: 14, margin: "0 0 4px" }}>Out of office</h3>
        <p className="cell-muted" style={{ margin: "0 0 8px", fontSize: 13 }}>
          {oooStartDate && oooEndDate
            ? outOfOfficeToday
              ? `Currently out of office (${oooStartDate} to ${oooEndDate} inclusive). Manual calls are blocked.`
              : `Scheduled out of office from ${oooStartDate} to ${oooEndDate} inclusive.`
            : "Set an inclusive date range to pause manual standup calls without revoking call consent."}
        </p>
        <form className="form-grid" onSubmit={onSaveOoo}>
          <label className="field-label">
            Start date
            <input
              name="ooo_start_date"
              type="date"
              required
              value={oooStart}
              onChange={(e) => setOooStart(e.target.value)}
            />
          </label>
          <label className="field-label">
            End date
            <input
              name="ooo_end_date"
              type="date"
              required
              min={oooStart || undefined}
              value={oooEnd}
              onChange={(e) => setOooEnd(e.target.value)}
            />
          </label>
          <div className="side-actions" style={{ alignItems: "flex-end" }}>
            <button type="submit" className="btn-ink btn-sm" disabled={pending}>
              Save out of office
            </button>
            {(oooStartDate || oooEndDate) && (
              <button
                type="button"
                className="btn-ghost btn-sm"
                disabled={pending}
                onClick={onClearOoo}
              >
                Clear out of office
              </button>
            )}
          </div>
        </form>
        {oooMsg && (
          <div className={`msg ${oooMsg.kind}`} role="status">
            {oooMsg.text}
          </div>
        )}
      </div>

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
