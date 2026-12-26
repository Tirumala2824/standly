"use client";

import { useRouter } from "next/navigation";
import { useId, useRef, useState } from "react";
import { deleteJSON, errorText, patchJSON, postJSON } from "@/lib/api";
import {
  ACCOUNT_CSV_TEMPLATE,
  downloadCsvTemplate,
  MAX_CSV_IMPORT_ROWS,
  parseAccountsCsv,
} from "@/lib/csv";
import type { ResolvedRole } from "@/lib/rbac";
import type {
  AccountView,
  BulkAccountImportResponse,
  BulkAccountImportRow,
} from "@/lib/types";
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
  const csvInputId = useId();
  const csvInputRef = useRef<HTMLInputElement | null>(null);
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
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const [csvBusy, setCsvBusy] = useState(false);
  const [csvFileName, setCsvFileName] = useState<string | null>(null);
  const [csvRows, setCsvRows] = useState<BulkAccountImportRow[]>([]);
  const [csvPreview, setCsvPreview] = useState<BulkAccountImportResponse | null>(null);
  const [csvMsg, setCsvMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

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

  function resetCsvState() {
    setCsvFileName(null);
    setCsvRows([]);
    setCsvPreview(null);
    if (csvInputRef.current) csvInputRef.current.value = "";
  }

  async function onCsvFileChange(ev: React.ChangeEvent<HTMLInputElement>) {
    const file = ev.target.files?.[0];
    if (!file) return;
    setCsvMsg(null);
    setCsvPreview(null);
    setCsvFileName(file.name);

    const text = await file.text();
    const { rows, parseError } = parseAccountsCsv(text, roles[0]?.id ?? "team");
    if (parseError) {
      setCsvRows([]);
      setCsvMsg({ kind: "err", text: parseError });
      return;
    }

    setCsvRows(rows);
    setCsvBusy(true);
    try {
      const res = await postJSON<BulkAccountImportResponse>(
        "/api/accounts/import",
        { dryRun: true, rows },
        { timeoutMs: 60_000 },
      );
      if (!res.ok) {
        setCsvMsg({ kind: "err", text: errorText(res.data, "Dry-run validation failed") });
        return;
      }
      const preview = res.data as BulkAccountImportResponse;
      setCsvPreview(preview);
      if (preview.invalidCount > 0) {
        setCsvMsg({
          kind: "err",
          text: `${preview.invalidCount} row${preview.invalidCount === 1 ? "" : "s"} failed validation. Fix the CSV and re-upload before importing.`,
        });
      } else {
        setCsvMsg({
          kind: "ok",
          text: `Dry-run passed: ${preview.validCount} account${preview.validCount === 1 ? "" : "s"} ready to import.`,
        });
      }
    } finally {
      setCsvBusy(false);
    }
  }

  async function onCsvCommit() {
    if (!csvPreview || csvPreview.invalidCount > 0 || csvRows.length === 0) return;
    setCsvBusy(true);
    setCsvMsg(null);
    try {
      const res = await postJSON<BulkAccountImportResponse>(
        "/api/accounts/import",
        { dryRun: false, rows: csvRows },
        { timeoutMs: 60_000 },
      );
      if (!res.ok) {
        const maybeBody = res.data as Partial<BulkAccountImportResponse>;
        if (Array.isArray(maybeBody.rows)) {
          setCsvPreview(maybeBody as BulkAccountImportResponse);
        }
        setCsvMsg({
          kind: "err",
          text: errorText(res.data, "Import failed; zero accounts were created."),
        });
        return;
      }
      const committed = res.data as BulkAccountImportResponse;
      setCsvMsg({
        kind: "ok",
        text: `Imported ${committed.createdCount} account${committed.createdCount === 1 ? "" : "s"} in one transaction.`,
      });
      resetCsvState();
      router.refresh();
    } finally {
      setCsvBusy(false);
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
        <div className="csv-import-head">
          <div>
            <h2>Bulk import accounts via CSV</h2>
            <p className="panel-note" style={{ marginTop: 4, marginBottom: 0 }}>
              Upload up to {MAX_CSV_IMPORT_ROWS} accounts. Passcodes (min 8 chars) are hashed with Argon2id and never
              echoed or logged.
            </p>
          </div>
          <div className="csv-import-controls">
            <button
              type="button"
              className="btn-ghost btn-sm"
              onClick={() => downloadCsvTemplate("standly-accounts-template.csv", ACCOUNT_CSV_TEMPLATE)}
            >
              Download CSV template
            </button>
            <button
              type="button"
              className="btn-ghost btn-sm"
              disabled={csvBusy}
              onClick={() => csvInputRef.current?.click()}
            >
              {csvBusy ? "Validating…" : csvFileName ? "Choose another CSV" : "Upload CSV"}
            </button>
            <input
              ref={csvInputRef}
              id={csvInputId}
              type="file"
              accept=".csv,text/csv"
              aria-label="Upload accounts CSV"
              hidden
              disabled={csvBusy}
              onChange={(ev) => void onCsvFileChange(ev)}
            />
          </div>
        </div>

        {csvMsg ? (
          <div className={csvMsg.kind === "err" ? "callout-warn" : "callout-dashed"} style={{ marginTop: 12 }}>
            {csvMsg.text}
          </div>
        ) : null}

        {csvPreview ? (
          <div className="csv-preview" style={{ marginTop: 12 }}>
            <div className="csv-preview-bar">
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <span className="mono" style={{ fontSize: 12 }}>
                  {csvFileName}
                </span>
                <Tag tone="pos">{csvPreview.validCount} valid</Tag>
                {csvPreview.invalidCount > 0 ? (
                  <Tag tone="neg">{csvPreview.invalidCount} invalid</Tag>
                ) : null}
              </div>
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <button
                  type="button"
                  className="btn-ink btn-sm"
                  disabled={csvBusy || csvPreview.invalidCount > 0 || csvPreview.validCount === 0}
                  onClick={() => void onCsvCommit()}
                >
                  {csvBusy
                    ? "Importing…"
                    : `Import ${csvPreview.validCount} account${csvPreview.validCount === 1 ? "" : "s"}`}
                </button>
                <button
                  type="button"
                  className="btn-ghost btn-sm"
                  disabled={csvBusy}
                  onClick={() => {
                    resetCsvState();
                    setCsvMsg(null);
                  }}
                >
                  Clear
                </button>
              </div>
            </div>

            <div className="csv-table-wrap">
              <table className="csv-preview-table">
                <thead>
                  <tr>
                    <th>Row</th>
                    <th>Name</th>
                    <th>Email</th>
                    <th>Title</th>
                    <th>Team</th>
                    <th>Role</th>
                    <th>Status</th>
                  </tr>
                </thead>
                <tbody>
                  {csvPreview.rows.map((r) => (
                    <tr key={`${r.row}-${r.email}`} data-invalid={!r.valid ? "true" : undefined}>
                      <td className="mono">{r.row}</td>
                      <td>{r.name || "—"}</td>
                      <td className="mono">{r.email || "—"}</td>
                      <td>{r.title || "—"}</td>
                      <td>{r.team || "—"}</td>
                      <td className="mono">{r.roleId || "—"}</td>
                      <td>
                        {r.valid ? (
                          <Tag tone="pos">Valid</Tag>
                        ) : (
                          <ul className="csv-err-list">
                            {r.errors.map((e, i) => (
                              <li key={i}>
                                <span className="mono">{e.field}</span>: {e.message}
                              </li>
                            ))}
                          </ul>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        ) : null}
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
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
