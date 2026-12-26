"use client";

import { useRouter } from "next/navigation";
import { useId, useState } from "react";
import { deleteJSON, errorText, patchJSON, postJSON } from "@/lib/api";
import type { ConnectorCatalogEntry, ConnectorView } from "@/lib/types";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";
import { Tag } from "./Tags";

function inferConnectorErrorFields(
  text: string,
  spec: ConnectorCatalogEntry | undefined,
): Set<string> {
  const lower = text.toLowerCase();
  const fields = new Set<string>();
  if (lower.includes("kind") || lower.includes("type")) fields.add("kind");
  if (lower.includes("name")) fields.add("name");
  for (const field of spec?.config_fields ?? []) {
    if (lower.includes(field.key.toLowerCase()) || lower.includes(field.label.toLowerCase())) {
      fields.add(`config:${field.key}`);
    }
  }
  for (const field of spec?.secret_fields ?? []) {
    if (
      lower.includes(field.key.toLowerCase()) ||
      lower.includes(field.label.toLowerCase()) ||
      lower.includes("secret") ||
      lower.includes("token") ||
      lower.includes("url")
    ) {
      fields.add(`secret:${field.key}`);
    }
  }
  if (fields.size === 0) {
    fields.add("name");
    for (const field of spec?.config_fields ?? []) {
      if (field.required) fields.add(`config:${field.key}`);
    }
    for (const field of spec?.secret_fields ?? []) {
      if (field.required) fields.add(`secret:${field.key}`);
    }
  }
  return fields;
}

export default function ConnectorsPanel({
  connectors,
  catalog,
}: {
  connectors: ConnectorView[];
  catalog: ConnectorCatalogEntry[];
}) {
  const router = useRouter();
  const statusId = useId();
  const [kind, setKind] = useState(catalog[0]?.kind ?? "slack");
  const [name, setName] = useState("");
  const [configValues, setConfigValues] = useState<Record<string, string>>({});
  const [secretValues, setSecretValues] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);
  const [invalidFields, setInvalidFields] = useState<Set<string>>(() => new Set());

  const selectedSpec = catalog.find((c) => c.kind === kind) ?? catalog[0];

  function clearFieldError(fieldKey: string) {
    setInvalidFields((prev) => {
      if (!prev.has(fieldKey)) return prev;
      const next = new Set(prev);
      next.delete(fieldKey);
      return next;
    });
  }

  function onKindChange(nextKind: string) {
    setKind(nextKind);
    setConfigValues({});
    setSecretValues({});
    setInvalidFields(new Set());
  }

  async function onCreate(ev: React.FormEvent) {
    ev.preventDefault();
    setInvalidFields(new Set());
    setBusy(true);
    setMsg(null);
    try {
      const res = await postJSON<{ connector: ConnectorView }>("/api/connectors", {
        kind,
        name: name.trim() || `${selectedSpec?.display_name ?? kind} Connector`,
        enabled: true,
        config: configValues,
        secrets: secretValues,
      });
      if (!res.ok) {
        const err = errorText(res.data, "Could not save connector");
        setInvalidFields(inferConnectorErrorFields(err, selectedSpec));
        setMsg({ kind: "err", text: err });
        return;
      }
      setMsg({ kind: "ok", text: `Saved ${selectedSpec?.display_name ?? kind} connector (secrets encrypted at rest).` });
      setName("");
      setConfigValues({});
      setSecretValues({});
      router.refresh();
    } catch {
      setInvalidFields(inferConnectorErrorFields("Could not save connector", selectedSpec));
      setMsg({ kind: "err", text: "Could not save connector" });
    } finally {
      setBusy(false);
    }
  }

  async function onToggle(conn: ConnectorView) {
    setRowBusy(conn.id);
    setMsg(null);
    try {
      const res = await patchJSON(`/api/connectors/${encodeURIComponent(conn.id)}`, {
        enabled: !conn.enabled,
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not update connector") });
        return;
      }
      setMsg({ kind: "ok", text: `${conn.name} ${!conn.enabled ? "enabled" : "disabled"}.` });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onTest(conn: ConnectorView) {
    setRowBusy(conn.id);
    setMsg(null);
    try {
      const res = await postJSON<{ result: { ok: boolean; message: string; latency_ms?: number } }>(
        `/api/connectors/${encodeURIComponent(conn.id)}/test`,
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Connector test failed") });
        return;
      }
      const result = "result" in res.data ? res.data.result : null;
      setMsg({
        kind: result?.ok ? "ok" : "err",
        text: result ? `${conn.name}: ${result.message}` : "Test completed.",
      });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onDelete(conn: ConnectorView) {
    setRowBusy(conn.id);
    setMsg(null);
    try {
      const res = await deleteJSON(`/api/connectors/${encodeURIComponent(conn.id)}`);
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not delete connector") });
        return;
      }
      setMsg({ kind: "ok", text: `Removed connector ${conn.name}.` });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  const fieldErrorProps = (fieldKey: string) =>
    invalidFields.has(fieldKey)
      ? { "aria-invalid": true as const, "aria-describedby": statusId }
      : {};

  return (
    <div className="stack-lg">
      <StatusMessage id={statusId} variant="banner" message={msg} />

      <section className="panel">
        <div className="panel-head">
          <h2>Add connector</h2>
          <span className="count">{catalog.length} types</span>
        </div>
        <p className="panel-note">
          Secrets are encrypted at rest using ChaCha20-Poly1305 or referenced via <span className="mono">env:VAR_NAME</span>{" "}
          and are always masked in API responses.
        </p>

        <form className="stack-lg" onSubmit={(ev) => void onCreate(ev)}>
          <div className="form-grid">
            <label className="field-label">
              Connector type
              <select
                value={kind}
                onChange={(e) => onKindChange(e.target.value)}
                {...fieldErrorProps("kind")}
              >
                {catalog.map((c) => (
                  <option key={c.kind} value={c.kind}>
                    {c.display_name}
                  </option>
                ))}
              </select>
            </label>
            <label className="field-label">
              Display name
              <input
                value={name}
                onChange={(e) => {
                  setName(e.target.value);
                  clearFieldError("name");
                }}
                placeholder={selectedSpec ? `${selectedSpec.display_name} — Production` : "Connector name"}
                required
                {...fieldErrorProps("name")}
              />
            </label>

            {(selectedSpec?.config_fields ?? []).map((field) => (
              <label key={`cfg-${field.key}`} className="field-label">
                {field.label}
                <input
                  type="text"
                  required={field.required}
                  placeholder={field.placeholder ?? ""}
                  value={configValues[field.key] ?? ""}
                  onChange={(e) => {
                    const val = e.target.value;
                    setConfigValues((prev) => ({ ...prev, [field.key]: val }));
                    clearFieldError(`config:${field.key}`);
                  }}
                  {...fieldErrorProps(`config:${field.key}`)}
                />
              </label>
            ))}

            {(selectedSpec?.secret_fields ?? []).map((field) => (
              <label key={`sec-${field.key}`} className="field-label">
                {field.label} (secret)
                <input
                  type="password"
                  required={field.required}
                  placeholder={field.placeholder ?? "secret or env:MY_VAR"}
                  value={secretValues[field.key] ?? ""}
                  onChange={(e) => {
                    const val = e.target.value;
                    setSecretValues((prev) => ({ ...prev, [field.key]: val }));
                    clearFieldError(`secret:${field.key}`);
                  }}
                  {...fieldErrorProps(`secret:${field.key}`)}
                />
              </label>
            ))}
          </div>

          {selectedSpec ? <p className="panel-note">{selectedSpec.description}</p> : null}

          <div>
            <button type="submit" className="btn-ink" disabled={busy}>
              {busy ? "Saving…" : "Save connector"}
            </button>
          </div>
        </form>
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>Configured connectors</h2>
          <span className="count">{connectors.length}</span>
        </div>
        {connectors.length === 0 ? (
          <div className="empty-box">
            No connectors configured yet. Add Slack, GitHub, Linear/Jira, Bolna Voice, or an Outbound Webhook above.
          </div>
        ) : (
          <ul className="side-list">
            {connectors.map((c) => (
              <li key={c.id}>
                <div className="side-row" style={{ gap: 12, flexWrap: "wrap" }}>
                  <div>
                    <span className="side-title">
                      {c.name} <Tag tone="quiet">{c.kind}</Tag>{" "}
                      {c.enabled ? <Tag tone="pos">Enabled</Tag> : <Tag tone="neg">Disabled</Tag>}
                      {c.last_test_ok === true ? <Tag tone="pos">Healthy</Tag> : null}
                      {c.last_test_ok === false ? <Tag tone="neg">Test failed</Tag> : null}
                    </span>
                    <span className="side-sub">
                      Config: <span className="mono">{JSON.stringify(c.config)}</span>
                    </span>
                    {Object.keys(c.secrets).length > 0 ? (
                      <span className="side-sub">
                        Secrets:{" "}
                        {Object.entries(c.secrets)
                          .map(([k, v]) => `${k}=${v}`)
                          .join(" · ")}
                      </span>
                    ) : null}
                    {c.last_test_message ? (
                      <span className="side-sub">
                        Last test ({c.last_tested_at ?? "—"}): {c.last_test_message}
                      </span>
                    ) : null}
                  </div>
                  <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                    <button
                      type="button"
                      className="btn btn-ghost"
                      disabled={rowBusy === c.id}
                      onClick={() => void onTest(c)}
                    >
                      {rowBusy === c.id ? "Testing…" : "Test"}
                    </button>
                    <button
                      type="button"
                      className="btn btn-ghost"
                      disabled={rowBusy === c.id}
                      onClick={() => void onToggle(c)}
                    >
                      {c.enabled ? "Disable" : "Enable"}
                    </button>
                    <button
                      type="button"
                      className="btn btn-ghost"
                      disabled={rowBusy === c.id}
                      onClick={() => void onDelete(c)}
                    >
                      Remove
                    </button>
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
