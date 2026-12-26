"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { deleteJSON, errorText, postJSON } from "@/lib/api";
import type { SessionView } from "@/lib/types";
import CollapsiblePanel from "./CollapsiblePanel";
import { Tag } from "./Tags";

export default function SessionManager({
  sessions,
  collapsible = false,
}: {
  sessions: SessionView[];
  collapsible?: boolean;
}) {
  const router = useRouter();
  const [busyId, setBusyId] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const [currentPasscode, setCurrentPasscode] = useState("");
  const [newPasscode, setNewPasscode] = useState("");
  const [changingPass, setChangingPass] = useState(false);

  async function revokeOne(id: string) {
    setBusyId(id);
    setMsg(null);
    try {
      const res = await deleteJSON<{ revoked: string }>(`/api/auth/sessions/${encodeURIComponent(id)}`);
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not revoke session") });
        return;
      }
      setMsg({ kind: "ok", text: "Session revoked." });
      router.refresh();
    } finally {
      setBusyId(null);
    }
  }

  async function revokeAll() {
    setBusyId("all");
    setMsg(null);
    try {
      const res = await postJSON<{ revoked_count?: number }>("/api/auth/sessions/revoke-all");
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not revoke sessions") });
        return;
      }
      setMsg({ kind: "ok", text: "All sessions revoked. Redirecting to login…" });
      router.push("/login");
      router.refresh();
    } finally {
      setBusyId(null);
    }
  }

  async function onChangePasscode(ev: React.FormEvent) {
    ev.preventDefault();
    setChangingPass(true);
    setMsg(null);
    try {
      const res = await postJSON("/api/auth/change-passcode", {
        current_passcode: currentPasscode,
        new_passcode: newPasscode,
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not update passcode") });
        return;
      }
      setCurrentPasscode("");
      setNewPasscode("");
      setMsg({ kind: "ok", text: "Passcode updated with Argon2id. Other sessions were revoked." });
      router.refresh();
    } finally {
      setChangingPass(false);
    }
  }

  const activeSessionsHeaderActions = (
    <>
      <span className="count">{sessions.length}</span>
      <button
        type="button"
        className="btn btn-ghost"
        disabled={busyId !== null}
        onClick={() => void revokeAll()}
      >
        {busyId === "all" ? "Revoking…" : "Sign out all devices"}
      </button>
    </>
  );

  const activeSessionsBody = (
    <>
      <p className="panel-note">
        Sessions are backed by server-side revocable tokens (HttpOnly, SameSite=Lax) with CSRF protection.
      </p>

      {msg ? (
        <div className={msg.kind === "err" ? "callout-warn" : "callout-dashed"} style={{ marginBottom: 12 }}>
          {msg.text}
        </div>
      ) : null}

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
    </>
  );

  const changePasscodeBody = (
    <>
      <p className="panel-note">Passcodes are hashed with Argon2id. Changing yours revokes other sessions.</p>
      <form className="stack-lg" onSubmit={(ev) => void onChangePasscode(ev)}>
        <div className="form-grid">
          <label className="field-label">
            Current passcode
            <input
              type="password"
              value={currentPasscode}
              onChange={(e) => setCurrentPasscode(e.target.value)}
              required
            />
          </label>
          <label className="field-label">
            New passcode (min 8 chars)
            <input
              type="password"
              minLength={8}
              value={newPasscode}
              onChange={(e) => setNewPasscode(e.target.value)}
              required
            />
          </label>
        </div>
        <div>
          <button type="submit" className="btn-ink" disabled={changingPass}>
            {changingPass ? "Updating…" : "Update passcode"}
          </button>
        </div>
      </form>
    </>
  );

  return (
    <div className="stack-lg">
      {collapsible ? (
        <CollapsiblePanel panelId="active-sessions" title="Active sessions" badge={activeSessionsHeaderActions}>
          {activeSessionsBody}
        </CollapsiblePanel>
      ) : (
        <section className="panel">
          <div className="panel-head">
            <h2>Active sessions</h2>
            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>{activeSessionsHeaderActions}</div>
          </div>
          {activeSessionsBody}
        </section>
      )}

      {collapsible ? (
        <CollapsiblePanel panelId="change-passcode" title="Change passcode">
          {changePasscodeBody}
        </CollapsiblePanel>
      ) : (
        <section className="panel">
          <div className="panel-head">
            <h2>Change passcode</h2>
          </div>
          {changePasscodeBody}
        </section>
      )}
    </div>
  );
}
