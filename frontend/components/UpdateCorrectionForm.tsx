"use client";

import { useRouter } from "next/navigation";
import { useId, useRef, useState, useTransition } from "react";
import { errorText, patchJSON } from "@/lib/api";
import type { UpdateRow } from "@/lib/types";
import { useDisclosureFocus } from "@/lib/useDisclosureFocus";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

const lines = (v: string) => v.split("\n").map((s) => s.trim()).filter(Boolean);

/** Human correction of extracted fields. Each change is stored as a labelled correction. */
export default function UpdateCorrectionForm({ update }: { update: UpdateRow }) {
  const router = useRouter();
  const statusId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const formRef = useRef<HTMLDivElement>(null);
  const blockersRef = useRef<HTMLTextAreaElement>(null);
  const [open, setOpen] = useState(false);
  const [pending, start] = useTransition();
  const [blockers, setBlockers] = useState(update.blockers.join("\n"));
  const [deps, setDeps] = useState(update.dependencies.join("\n"));
  const [plan, setPlan] = useState(update.today_plan ?? "");
  const [note, setNote] = useState("");
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

  useDisclosureFocus({
    open,
    pending,
    containerRef: formRef,
    initialFocus: blockersRef,
    returnFocus: triggerRef,
    onClose: () => setOpen(false),
  });

  const hasError = msg?.kind === "err";
  const clearError = () => {
    if (msg?.kind === "err") setMsg(null);
  };

  const save = () =>
    start(async () => {
      const body: Record<string, unknown> = { note: note || null };
      if (lines(blockers).join("\n") !== update.blockers.join("\n")) body.blockers = lines(blockers);
      if (lines(deps).join("\n") !== update.dependencies.join("\n")) body.dependencies = lines(deps);
      if (plan.trim() !== (update.today_plan ?? "")) body.today_plan = plan.trim();
      if (Object.keys(body).length === 1) {
        setMsg({ kind: "err", text: "Nothing changed" });
        return;
      }
      setMsg(null);
      const res = await patchJSON(`/api/updates/${update.id}`, body);
      setMsg(res.ok ? { kind: "ok", text: "Saved. Insights recompute from the corrected update." } : { kind: "err", text: errorText(res.data, "Could not save") });
      if (res.ok) router.refresh();
    });

  const errorFieldProps = hasError
    ? { "aria-invalid": true as const, "aria-describedby": statusId }
    : {};

  return (
    <div>
      {!open ? (
        <button ref={triggerRef} type="button" className="btn-ghost btn-sm" onClick={() => setOpen(true)}>
          Correct this update
        </button>
      ) : (
        <div ref={formRef} className="review-form">
          <label className="field-label">
            Blockers (one per line)
            <textarea
              ref={blockersRef}
              rows={3}
              value={blockers}
              onChange={(e) => {
                setBlockers(e.target.value);
                clearError();
              }}
              {...errorFieldProps}
            />
          </label>
          <label className="field-label">
            Dependencies, as “Full Name - what” (one per line)
            <textarea
              rows={2}
              value={deps}
              onChange={(e) => {
                setDeps(e.target.value);
                clearError();
              }}
              {...errorFieldProps}
            />
          </label>
          <label className="field-label">
            Today&apos;s plan
            <textarea
              rows={2}
              value={plan}
              onChange={(e) => {
                setPlan(e.target.value);
                clearError();
              }}
              {...errorFieldProps}
            />
          </label>
          <input placeholder="Why (optional)" value={note} onChange={(e) => setNote(e.target.value)} maxLength={300} aria-label="Reason for correction" />
          <div className="side-actions" style={{ marginTop: 0 }}>
            <button type="button" className="btn-ink btn-sm" disabled={pending} onClick={save}>
              {pending ? "Saving…" : "Save correction"}
            </button>
            <button type="button" className="btn-ghost btn-sm" onClick={() => setOpen(false)}>
              Cancel
            </button>
          </div>
        </div>
      )}
      <StatusMessage id={statusId} message={msg} />
    </div>
  );
}
