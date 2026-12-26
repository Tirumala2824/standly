"use client";

import { useRouter } from "next/navigation";
import { useId, useState } from "react";
import { deleteJSON, errorText, patchJSON, postJSON } from "@/lib/api";
import type { ResolvedRole } from "@/lib/rbac";
import type { AccountView } from "@/lib/types";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";
import { RoleTag, Tag } from "./Tags";

type AccountField = "name" | "email" | "title" | "team" | "roleId" | "passcode";

function inferAccountErrorFields(text: string): Set<AccountField> {
  const lower = text.toLowerCase();
  const fields = new Set<AccountField>();
  if (lower.includes("name")) fields.add("name");
  if (lower.includes("email") || lower.includes("already exists") || lower.includes("duplicate")) {
    fields.add("email");
  }
  if (lower.includes("title")) fields.add("title");
  if (lower.includes("team")) fields.add("team");
  if (lower.includes("role")) fields.add("roleId");
  if (lower.includes("passcode") || lower.includes("password") || lower.includes("char")) {
    fields.add("passcode");
  }
  if (fields.size === 0) {
    fields.add("name");
    fields.add("email");
    fields.add("passcode");
  }
  return fields;
}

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
  const statusId = useId();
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
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);
  const [invalidFields, setInvalidFields] = useState<Set<AccountField>>(() => new Set());
  const [resetInvalid, setResetInvalid] = useState(false);

  const roleMap = new Map(roles.map((r) => [r.id, r]));

  function clearFieldError(field: AccountField) {
    setInvalidFields((prev) => {
      if (!prev.has(field)) return prev;
      const next = new Set(prev);
      next.delete(field);
      return next;
    });
  }

  async function onCreate(ev: React.FormEvent) {
    ev.preventDefault();
    setInvalidFields(new Set());
    setResetInvalid(false);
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
        const err = errorText(res.data, "Could not create account");
        setInvalidFields(inferAccountErrorFields(err));
        setMsg({ kind: "err", text: err });
        return;
      }
      setMsg({ kind: "ok", text: `Created account for ${email}.` });
      setName("");
      setEmail("");
      setTitle("");
      setTeam("");
      setPasscode("");
      router.refresh();
    } catch {
      setInvalidFields(new Set(["name", "email", "passcode"]));
      setMsg({ kind: "err", text: "Could not create account" });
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
    setInvalidFields(new Set());
    setResetInvalid(false);
    setRowBusy(accountId);
    setMsg(null);
    try {
      const res = await postJSON(`/api/accounts/${encodeURIComponent(accountId)}/reset-passcode`, {
        new_passcode: resetPasscode,
      });
      if (!res.ok) {
        setResetInvalid(true);
        setMsg({ kind: "err", text: errorText(res.data, "Could not reset passcode") });
        return;
      }
      setResetTarget(null);
      setResetPasscode("");
      setMsg({ kind: "ok", text: "Passcode reset and existing sessions revoked." });
      router.refresh();
    } catch {
      setResetInvalid(true);
      setMsg({ kind: "err", text: "Could not reset passcode" });
    } finally {
      setRowBusy(null);
    }
  }

  const fieldErrorProps = (field: AccountField) =>
    invalidFields.has(field)
      ? { "aria-invalid": true as const, "aria-describedby": statusId }
      : {};

  return (
    <div className="stack-lg">
      <StatusMessage id={statusId} variant="banner" message={msg} />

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
              <input
                value={name}
                onChange={(e) => {
                  setName(e.target.value);
                  clearFieldError("name");
                }}
                placeholder="Priya Nair"
                required
                {...fieldErrorProps("name")}
              />
            </label>
            <label className="field-label">
              Work email
              <input
                type="email"
                value={email}
                onChange={(e) => {
                  setEmail(e.target.value);
                  clearFieldError("email");
                }}
                placeholder="priya.nair@company.com"
                required
                {...fieldErrorProps("email")}
              />
            </label>
            <label className="field-label">
              Title
              <input
                value={title}
                onChange={(e) => {
                  setTitle(e.target.value);
                  clearFieldError("title");
                }}
                placeholder="Staff Engineer"
                required
                {...fieldErrorProps("title")}
              />
            </label>
            <label className="field-label">
              Team
              <input
                value={team}
                onChange={(e) => {
                  setTeam(e.target.value);
                  clearFieldError("team");
                }}
                placeholder="Platform Engineering"
                {...fieldErrorProps("team")}
              />
            </label>
            <label className="field-label">
              Role
              <select
                value={roleId}
                onChange={(e) => {
                  setRoleId(e.target.value);
                  clearFieldError("roleId");
                }}
                {...fieldErrorProps("roleId")}
              >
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
                onChange={(e) => {
                  setPasscode(e.target.value);
                  clearFieldError("passcode");
                }}
                required
                {...fieldErrorProps("passcode")}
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
                          setResetTarget(resetTarget === a.id ? null : a.id);
                          setResetPasscode("");
                          setResetInvalid(false);
                        }}
                      >
                        Reset passcode
                      </button>
                      {a.active ? (
                        <button
                          type="button"
                          className="btn btn-ghost"
                          disabled={rowBusy === a.id || isSelf}
                          title={isSelf ? "Cannot deactivate your own account" : undefined}
                          onClick={() => void onDeactivate(a.id)}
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
                        aria-label={`New passcode for ${a.name}`}
                        placeholder="New passcode (min 8 chars)"
                        value={resetPasscode}
                        onChange={(e) => {
                          setResetPasscode(e.target.value);
                          setResetInvalid(false);
                        }}
                        required
                        aria-invalid={resetInvalid ? true : undefined}
                        aria-describedby={resetInvalid ? statusId : undefined}
                      />
                      <button type="submit" className="btn-ink" disabled={rowBusy === a.id}>
                        Confirm reset
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        onClick={() => {
                          setResetTarget(null);
                          setResetInvalid(false);
                        }}
                      >
                        Cancel
                      </button>
                    </form>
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
