"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { deleteJSON, errorText, patchJSON, postJSON } from "@/lib/api";
import type { ResolvedRole } from "@/lib/rbac";
import type { AccountView } from "@/lib/types";
import { RoleTag, Tag } from "./Tags";

export default function AccountManager({
  accounts,
  roles,
  currentUserId,
}: {
  accounts: AccountView[];
  roles: ResolvedRole[];
  currentUserId: string;
}) {
  const router = useRouter();
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [title, setTitle] = useState("");
  const [team, setTeam] = useState("");
  const [roleId, setRoleId] = useState(roles[0]?.id ?? "team");
  const [passcode, setPasscode] = useState("");
  const [busy, setBusy] = useState(false);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [resetTarget, setResetTarget] = useState<string | null>(null);
  const [resetPasscode, setResetPasscode] = useState("");
  const [confirmDeactivateId, setConfirmDeactivateId] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const roleMap = new Map(roles.map((r) => [r.id, r]));

  async function onCreate(ev: React.FormEvent) {
    ev.preventDefault();
    setBusy(true);
    setMsg(null);
    try {
      const res = await postJSON<{ account: AccountView }>("/api/accounts", {
        name,
        email,
        title,
        team,
        roleId,
        passcode,
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not create account") });
        return;
      }
      setMsg({ kind: "ok", text: `Created account for ${email}.` });
      setName("");
      setEmail("");
      setTitle("");
      setTeam("");
      setPasscode("");
      router.refresh();
    } finally {
      setBusy(false);
    }
  }

  async function onRoleChange(accountId: string, nextRoleId: string) {
    setRowBusy(accountId);
    setMsg(null);
    try {
      const res = await patchJSON(`/api/accounts/${encodeURIComponent(accountId)}`, { roleId: nextRoleId });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not update role") });
        return;
      }
      setMsg({ kind: "ok", text: "Updated account role." });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onDeactivate(accountId: string) {
    setRowBusy(accountId);
    setMsg(null);
    try {
      const res = await deleteJSON(`/api/accounts/${encodeURIComponent(accountId)}`);
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not deactivate account") });
        return;
      }
      setConfirmDeactivateId(null);
      setMsg({ kind: "ok", text: "Account deactivated and active sessions revoked." });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onReactivate(accountId: string) {
    setRowBusy(accountId);
    setMsg(null);
    try {
      const res = await patchJSON(`/api/accounts/${encodeURIComponent(accountId)}`, { active: true });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not reactivate account") });
        return;
      }
      setMsg({ kind: "ok", text: "Account reactivated." });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onResetPasscode(ev: React.FormEvent, accountId: string) {
    ev.preventDefault();
    setRowBusy(accountId);
    setMsg(null);
    try {
      const res = await postJSON(`/api/accounts/${encodeURIComponent(accountId)}/reset-passcode`, {
        new_passcode: resetPasscode,
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not reset passcode") });
        return;
      }
      setResetTarget(null);
      setResetPasscode("");
      setMsg({ kind: "ok", text: "Passcode reset and existing sessions revoked." });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  return (
    <div className="stack-lg">
      {msg ? (
        <div className={msg.kind === "err" ? "callout-warn" : "callout-dashed"}>{msg.text}</div>
      ) : null}

      <section className="panel">
        <div className="panel-head">
          <h2>Create account</h2>
        </div>
        <p className="panel-note">
          Every account mutation is RBAC-enforced and recorded in the audit log. Passcodes are hashed with Argon2id.
        </p>
        <form className="stack-lg" onSubmit={(ev) => void onCreate(ev)}>
          <div className="form-grid">
            <label className="field-label">
              Full name
              <input value={name} onChange={(e) => setName(e.target.value)} placeholder="Priya Nair" required />
            </label>
            <label className="field-label">
              Work email
              <input
                type="email"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                placeholder="priya.nair@company.com"
                required
              />
            </label>
            <label className="field-label">
              Title
              <input value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Staff Engineer" required />
            </label>
            <label className="field-label">
              Team
              <input value={team} onChange={(e) => setTeam(e.target.value)} placeholder="Platform Engineering" />
            </label>
            <label className="field-label">
              Role
              <select value={roleId} onChange={(e) => setRoleId(e.target.value)}>
                {roles.map((r) => (
                  <option key={r.id} value={r.id}>
                    {r.label} ({r.scope})
                  </option>
                ))}
              </select>
            </label>
            <label className="field-label">
              Initial passcode (min 8 chars)
              <input
                type="password"
                minLength={8}
                value={passcode}
                onChange={(e) => setPasscode(e.target.value)}
                required
              />
            </label>
          </div>
          <div>
            <button type="submit" className="btn-ink" disabled={busy}>
              {busy ? "Creating…" : "Create account"}
            </button>
          </div>
        </form>
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>All accounts</h2>
          <span className="count">{accounts.length}</span>
        </div>
        {accounts.length === 0 ? (
          <div className="empty-box">No accounts yet.</div>
        ) : (
          <ul className="side-list">
            {accounts.map((a) => {
              const role = roleMap.get(a.roleId);
              const isSelf = a.id === currentUserId;
              return (
                <li key={a.id}>
                  <div className="side-row" style={{ gap: 12, flexWrap: "wrap" }}>
                    <div>
                      <span className="side-title">
                        {a.name}{" "}
                        {role ? <RoleTag label={role.label} tone={role.tone} /> : <Tag tone="quiet">{a.roleId}</Tag>}{" "}
                        {a.active ? <Tag tone="pos">Active</Tag> : <Tag tone="neg">Deactivated</Tag>}
                        {isSelf ? <Tag tone="quiet">You</Tag> : null}
                      </span>
                      <span className="side-sub">
                        <span className="mono">{a.email}</span> · {a.title}
                        {a.team ? ` · ${a.team}` : ""}
                      </span>
                    </div>
                    <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                      <select
                        aria-label={`Role for ${a.name}`}
                        value={a.roleId}
                        disabled={rowBusy === a.id}
                        onChange={(e) => void onRoleChange(a.id, e.target.value)}
                      >
                        {roles.map((r) => (
                          <option key={r.id} value={r.id}>
                            {r.label}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        disabled={rowBusy === a.id}
                        onClick={() => {
                          setConfirmDeactivateId((prev) => (prev === a.id ? null : prev));
                          setResetTarget(resetTarget === a.id ? null : a.id);
                          setResetPasscode("");
                        }}
                      >
                        Reset passcode
                      </button>
                      {a.active ? (
                        <button
                          type="button"
                          className="btn btn-ghost"
                          disabled={rowBusy === a.id || isSelf}
                          aria-expanded={confirmDeactivateId === a.id}
                          title={isSelf ? "Cannot deactivate your own account" : undefined}
                          onClick={() => {
                            setResetTarget((prev) => (prev === a.id ? null : prev));
                            setConfirmDeactivateId(confirmDeactivateId === a.id ? null : a.id);
                          }}
                        >
                          Deactivate
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn btn-ghost"
                          disabled={rowBusy === a.id}
                          onClick={() => void onReactivate(a.id)}
                        >
                          Reactivate
                        </button>
                      )}
                    </div>
                  </div>
                  {resetTarget === a.id ? (
                    <form
                      onSubmit={(ev) => void onResetPasscode(ev, a.id)}
                      style={{ display: "flex", gap: 8, marginTop: 10, alignItems: "center", flexWrap: "wrap" }}
                    >
                      <input
                        type="password"
                        minLength={8}
                        placeholder="New passcode (min 8 chars)"
                        value={resetPasscode}
                        onChange={(e) => setResetPasscode(e.target.value)}
                        required
                      />
                      <button type="submit" className="btn-ink" disabled={rowBusy === a.id}>
                        Confirm reset
                      </button>
                      <button type="button" className="btn btn-ghost" onClick={() => setResetTarget(null)}>
                        Cancel
                      </button>
                    </form>
                  ) : null}
                  {confirmDeactivateId === a.id && a.active ? (
                    <div
                      role="group"
                      aria-label={`Confirm deactivation of ${a.name}`}
                      style={{ display: "flex", gap: 8, marginTop: 10, alignItems: "center", flexWrap: "wrap" }}
                    >
                      <span className="side-sub">
                        Deactivate <strong>{a.name}</strong>? Active sessions will be revoked immediately.
                      </span>
                      <button
                        type="button"
                        className="btn-ink"
                        disabled={rowBusy === a.id}
                        onClick={() => void onDeactivate(a.id)}
                      >
                        Confirm deactivate
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        disabled={rowBusy === a.id}
                        onClick={() => setConfirmDeactivateId(null)}
                      >
                        Cancel
                      </button>
                    </div>
                  ) : null}
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
