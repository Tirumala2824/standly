"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";

const splitLines = (v: string) =>
  v
    .split("\n")
    .map((s) => s.trim())
    .filter(Boolean);

/** Structured text standup check-in fallback when voice calls fail or are cancelled. */
export default function TextCheckInForm({
  callId,
  defaultOpen = false,
  heading = "Submit text standup",
}: {
  callId?: number;
  defaultOpen?: boolean;
  heading?: string;
}) {
  const router = useRouter();
  const [open, setOpen] = useState(defaultOpen);
  const [pending, start] = useTransition();
  const [yesterday, setYesterday] = useState("");
  const [todayPlan, setTodayPlan] = useState("");
  const [blockers, setBlockers] = useState("");
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  if (!open) {
    return (
      <div style={{ marginTop: 12 }}>
        <button type="button" className="btn-ink btn-sm" onClick={() => setOpen(true)}>
          {heading}
        </button>
      </div>
    );
  }

  const submit = (ev: React.FormEvent) => {
    ev.preventDefault();
    const y = yesterday.trim();
    const t = todayPlan.trim();
    if (!y || !t) {
      setMsg({
        kind: "err",
        text: "Please enter both yesterday's progress and today's plan.",
      });
      return;
    }
    start(async () => {
      setMsg(null);
      const res = await postJSON("/api/me/check-in", {
        yesterday_update: y,
        today_plan: t,
        blockers: splitLines(blockers),
        call_id: callId ?? null,
      });
      if (!res.ok) {
        setMsg({
          kind: "err",
          text: errorText(res.data, "Could not submit text standup"),
        });
        return;
      }
      setYesterday("");
      setTodayPlan("");
      setBlockers("");
      setMsg({
        kind: "ok",
        text: "Text standup saved. It now appears in your updates and today's daily report.",
      });
      router.refresh();
    });
  };

  return (
    <form className="review-form" onSubmit={submit} style={{ marginTop: 12 }}>
      <label className="field-label">
        Yesterday&apos;s progress
        <textarea
          rows={2}
          required
          value={yesterday}
          onChange={(e) => setYesterday(e.target.value)}
          placeholder="What did you complete yesterday?"
        />
      </label>
      <label className="field-label">
        Today&apos;s plan
        <textarea
          rows={2}
          required
          value={todayPlan}
          onChange={(e) => setTodayPlan(e.target.value)}
          placeholder="What are you planning to work on today?"
        />
      </label>
      <label className="field-label">
        Blockers (optional, one per line)
        <textarea
          rows={2}
          value={blockers}
          onChange={(e) => setBlockers(e.target.value)}
          placeholder="Any blockers or dependencies?"
        />
      </label>
      <div className="side-actions" style={{ marginTop: 0 }}>
        <button type="submit" className="btn-ink btn-sm" disabled={pending}>
          {pending ? "Submitting…" : "Submit text standup"}
        </button>
        {!defaultOpen ? (
          <button
            type="button"
            className="btn-ghost btn-sm"
            disabled={pending}
            onClick={() => setOpen(false)}
          >
            Cancel
          </button>
        ) : null}
      </div>
      {msg ? (
        <div className={`msg ${msg.kind}`} role="status">
          {msg.text}
        </div>
      ) : null}
    </form>
  );
}
