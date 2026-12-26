"use client";

import { useRouter } from "next/navigation";
import { useId, useState } from "react";
import { deleteJSON, errorText, postJSON } from "@/lib/api";
import type { SessionView } from "@/lib/types";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";
import { Tag } from "./Tags";

type PasscodeField = "current" | "new";

function inferPasscodeErrorFields(text: string): Set<PasscodeField> {
  const lower = text.toLowerCase();
  const fields = new Set<PasscodeField>();
  if (lower.includes("current") || lower.includes("incorrect") || lower.includes("wrong") || lower.includes("invalid")) {
    fields.add("current");
  }
  if (lower.includes("new") || lower.includes("length") || lower.includes("char") || lower.includes("short") || lower.includes("8")) {
    fields.add("new");
  }
  if (fields.size === 0) {
    fields.add("current");
    fields.add("new");
  }
  return fields;
}

export default function SessionManager({ sessions }: { sessions: SessionView[] }) {
  const router = useRouter();
  const passcodeStatusId = useId();
  const [busyId, setBusyId] = useState<string | null>(null);
  const [sessionMsg, setSessionMsg] = useState<StatusMessageValue | null>(null);
  const [passcodeMsg, setPasscodeMsg] = useState<StatusMessageValue | null>(null);
  const [invalidPasscodeFields, setInvalidPasscodeFields] = useState<Set<PasscodeField>>(() => new Set());

  const [currentPasscode, setCurrentPasscode] = useState("");
  const [newPasscode, setNewPasscode] = useState("");
  const [changingPass, setChangingPass] = useState(false);

  function clearPasscodeFieldError(field: PasscodeField) {
    setInvalidPasscodeFields((prev) => {
      if (!prev.has(field)) return prev;
      const next = new Set(prev);
      next.delete(field);
      return next;
    });
  }

  async function revokeOne(id: string) {
    setBusyId(id);
    setSessionMsg(null);
    try {
      const res = await deleteJSON<{ revoked: string }>(`/api/auth/sessions/${encodeURIComponent(id)}`);
      if (!res.ok) {
        setSessionMsg({ kind: "err", text: errorText(res.data, "Could not revoke session") });
        return;
      }
      setSessionMsg({ kind: "ok", text: "Session revoked." });
      router.refresh();
    } finally {
      setBusyId(null);
    }
  }

  async function revokeAll() {
    setBusyId("all");
    setSessionMsg(null);
    try {
      const res = await postJSON<{ revoked_count?: number }>("/api/auth/sessions/revoke-all");
      if (!res.ok) {
        setSessionMsg({ kind: "err", text: errorText(res.data, "Could not revoke sessions") });
        return;
      }
      setSessionMsg({ kind: "ok", text: "All sessions revoked. Redirecting to login…" });
      router.push("/login");
      router.refresh();
    } finally {
      setBusyId(null);
    }
  }

  async function onChangePasscode(ev: React.FormEvent) {
    ev.preventDefault();
    setInvalidPasscodeFields(new Set());
    setChangingPass(true);
    setPasscodeMsg(null);
    try {
      const res = await postJSON("/api/auth/change-passcode", {
        current_passcode: currentPasscode,
        new_passcode: newPasscode,
      });
      if (!res.ok) {
        const err = errorText(res.data, "Could not update passcode");
        setInvalidPasscodeFields(inferPasscodeErrorFields(err));
        setPasscodeMsg({ kind: "err", text: err });
        return;
      }
      setCurrentPasscode("");
      setNewPasscode("");
      setPasscodeMsg({ kind: "ok", text: "Passcode updated with Argon2id. Other sessions were revoked." });
      router.refresh();
    } catch {
      setInvalidPasscodeFields(new Set(["current", "new"]));
      setPasscodeMsg({ kind: "err", text: "Could not update passcode" });
    } finally {
      setChangingPass(false);
    }
  }

  const passcodeFieldErrorProps = (field: PasscodeField) =>
    invalidPasscodeFields.has(field)
      ? { "aria-invalid": true as const, "aria-describedby": passcodeStatusId }
      : {};

  return (
    <div className="stack-lg">
      <section className="panel">
        <div className="panel-head">
          <h2>Active sessions</h2>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <span className="count">{sessions.length}</span>
            <button
              type="button"
              className="btn btn-ghost"
              disabled={busyId !== null}
              onClick={() => void revokeAll()}
            >
              {busyId === "all" ? "Revoking…" : "Sign out all devices"}
            </button>
          </div>
        </div>
        <p className="panel-note">
          Sessions are backed by server-side revocable tokens (HttpOnly, SameSite=Lax) with CSRF protection.
        </p>

        <StatusMessage variant="banner" message={sessionMsg} />

        {sessions.length === 0 ? (
          <div className="empty-box">No active sessions found.</div>
        ) : (
          <ul className="side-list">
            {sessions.map((s) => (
              <li key={s.id}>
                <div className="side-row">
                  <div>
                    <span className="side-title">
                      <span className="mono">{s.id.slice(0, 8)}</span>{" "}
                      {s.is_current ? <Tag tone="pos">Current device</Tag> : <Tag tone="quiet">Active</Tag>}
                    </span>
                    <span className="side-sub">
                      IP: <span className="mono">{s.ip_address || "unknown"}</span> · Agent:{" "}
                      {s.user_agent ? s.user_agent.slice(0, 64) : "unknown"}
                    </span>
                    <span className="side-sub">
                      Created: <span className="mono">{s.created_at}</span> · Expires:{" "}
                      <span className="mono">{s.expires_at}</span>
                    </span>
                  </div>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    disabled={busyId !== null}
                    onClick={() => void revokeOne(s.id)}
                  >
                    {busyId === s.id ? "Revoking…" : "Revoke"}
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>Change passcode</h2>
        </div>
        <p className="panel-note">Passcodes are hashed with Argon2id. Changing yours revokes other sessions.</p>
        <StatusMessage id={passcodeStatusId} variant="banner" message={passcodeMsg} />
        <form className="stack-lg" onSubmit={(ev) => void onChangePasscode(ev)}>
          <div className="form-grid">
            <label className="field-label">
              Current passcode
              <input
                type="password"
                value={currentPasscode}
                onChange={(e) => {
                  setCurrentPasscode(e.target.value);
                  clearPasscodeFieldError("current");
                }}
                required
                {...passcodeFieldErrorProps("current")}
              />
            </label>
            <label className="field-label">
              New passcode (min 8 chars)
              <input
                type="password"
                minLength={8}
                value={newPasscode}
                onChange={(e) => {
                  setNewPasscode(e.target.value);
                  clearPasscodeFieldError("new");
                }}
                required
                {...passcodeFieldErrorProps("new")}
              />
            </label>
          </div>
          <div>
            <button type="submit" className="btn-ink" disabled={changingPass}>
              {changingPass ? "Updating…" : "Update passcode"}
            </button>
          </div>
        </form>
      </section>
    </div>
  );
}
