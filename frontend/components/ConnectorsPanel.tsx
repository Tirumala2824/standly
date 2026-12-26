"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { deleteJSON, errorText, patchJSON, postJSON } from "@/lib/api";
import type { ConnectorCatalogEntry, ConnectorView, McpToolView } from "@/lib/types";
import { Tag } from "./Tags";

export default function ConnectorsPanel({
  connectors,
  catalog,
}: {
  connectors: ConnectorView[];
  catalog: ConnectorCatalogEntry[];
}) {
  const router = useRouter();
  const [kind, setKind] = useState(catalog[0]?.kind ?? "slack");
  const [name, setName] = useState("");
  const [configValues, setConfigValues] = useState<Record<string, string>>({});
  const [secretValues, setSecretValues] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [toolBusy, setToolBusy] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const selectedSpec = catalog.find((c) => c.kind === kind) ?? catalog[0];

  function onKindChange(nextKind: string) {
    setKind(nextKind);
    setConfigValues({});
    setSecretValues({});
  }

  async function onCreate(ev: React.FormEvent) {
    ev.preventDefault();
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
        setMsg({ kind: "err", text: errorText(res.data, "Could not save connector") });
        return;
      }
      setMsg({ kind: "ok", text: `Saved ${selectedSpec?.display_name ?? kind} connector (secrets encrypted at rest).` });
      setName("");
      setConfigValues({});
      setSecretValues({});
      router.refresh();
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

  async function onRefreshMcpTools(conn: ConnectorView) {
    setRowBusy(conn.id);
    setMsg(null);
    try {
      const res = await postJSON<{ tools?: McpToolView[]; result?: { message?: string } }>(
        `/api/connectors/${encodeURIComponent(conn.id)}/mcp/refresh`,
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not refresh MCP tools") });
        return;
      }
      const count = "tools" in res.data && Array.isArray(res.data.tools) ? res.data.tools.length : 0;
      const summary =
        "result" in res.data && res.data.result?.message
          ? res.data.result.message
          : `Refreshed ${count} MCP tool(s).`;
      setMsg({ kind: "ok", text: `${conn.name}: ${summary}` });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onToggleToolApproval(conn: ConnectorView, tool: McpToolView) {
    const key = `${conn.id}:${tool.tool_name}`;
    setToolBusy(key);
    setMsg(null);
    try {
      const nextApproval = !tool.requires_approval;
      const res = await patchJSON<{ tool: McpToolView }>(
        `/api/connectors/${encodeURIComponent(conn.id)}/mcp/tools/${encodeURIComponent(tool.tool_name)}`,
        { requires_approval: nextApproval },
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not update MCP tool policy") });
        return;
      }
      setMsg({
        kind: "ok",
        text: `${conn.name} · ${tool.tool_name}: human approval ${nextApproval ? "enabled" : "disabled"}.`,
      });
      router.refresh();
    } finally {
      setToolBusy(null);
    }
  }

  return (
    <div className="stack-lg">
      {msg ? (
        <div className={msg.kind === "err" ? "callout-warn" : "callout-dashed"}>{msg.text}</div>
      ) : null}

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
              <select value={kind} onChange={(e) => onKindChange(e.target.value)}>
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
                onChange={(e) => setName(e.target.value)}
                placeholder={selectedSpec ? `${selectedSpec.display_name} — Production` : "Connector name"}
                required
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
                  }}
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
                  }}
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
            No connectors configured yet. Add Slack, GitHub, Linear/Jira, Bolna Voice, an Outbound Webhook, or a
            Streamable HTTP MCP server above.
          </div>
        ) : (
          <ul className="side-list">
            {connectors.map((c) => {
              const mcpTools = c.mcp_tools ?? [];
              return (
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
                    <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        disabled={rowBusy === c.id}
                        onClick={() => void onTest(c)}
                      >
                        {rowBusy === c.id ? "Testing…" : "Test"}
                      </button>
                      {c.kind === "mcp_http" ? (
                        <button
                          type="button"
                          className="btn btn-ghost"
                          disabled={rowBusy === c.id}
                          onClick={() => void onRefreshMcpTools(c)}
                        >
                          {rowBusy === c.id ? "Refreshing…" : "Refresh tools"}
                        </button>
                      ) : null}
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

                  {c.kind === "mcp_http" ? (
                    <div
                      style={{
                        marginTop: 12,
                        paddingTop: 12,
                        borderTop: "1px dashed var(--line, rgba(255,255,255,0.12))",
                      }}
                    >
                      <div
                        style={{
                          display: "flex",
                          justifyContent: "space-between",
                          alignItems: "center",
                          marginBottom: 8,
                        }}
                      >
                        <span className="side-title" style={{ fontSize: "0.9rem" }}>
                          Discovered MCP tools ({mcpTools.length})
                        </span>
                      </div>
                      {mcpTools.length === 0 ? (
                        <span className="side-sub">
                          No remote tools cached yet. Click Test or Refresh tools to run MCP initialize and tools/list.
                        </span>
                      ) : (
                        <ul className="side-list" style={{ marginTop: 6 }}>
                          {mcpTools.map((tool) => {
                            const busyKey = `${c.id}:${tool.tool_name}`;
                            return (
                              <li key={tool.tool_name} style={{ padding: "8px 0" }}>
                                <div className="side-row" style={{ gap: 12, flexWrap: "wrap" }}>
                                  <div style={{ flex: "1 1 280px" }}>
                                    <span className="side-title">
                                      <span className="mono">{tool.tool_name}</span>{" "}
                                      <Tag tone="quiet">perm:{tool.required_permission}</Tag>{" "}
                                      {tool.requires_approval ? (
                                        <Tag tone="warn">Approval required</Tag>
                                      ) : (
                                        <Tag tone="pos">Auto-run</Tag>
                                      )}
                                    </span>
                                    {tool.description ? <span className="side-sub">{tool.description}</span> : null}
                                    <details style={{ marginTop: 4 }}>
                                      <summary className="side-sub" style={{ cursor: "pointer" }}>
                                        Input JSON Schema
                                      </summary>
                                      <pre
                                        className="mono"
                                        style={{
                                          fontSize: "0.75rem",
                                          marginTop: 6,
                                          padding: 10,
                                          overflowX: "auto",
                                          background: "rgba(0, 0, 0, 0.04)",
                                          border: "1px solid rgba(0, 0, 0, 0.08)",
                                          borderRadius: 6,
                                        }}
                                      >
                                        {JSON.stringify(tool.input_schema, null, 2)}
                                      </pre>
                                    </details>
                                  </div>
                                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                                    <label
                                      style={{
                                        display: "inline-flex",
                                        alignItems: "center",
                                        gap: 6,
                                        fontSize: "0.85rem",
                                        cursor: "pointer",
                                      }}
                                    >
                                      <input
                                        type="checkbox"
                                        checked={tool.requires_approval}
                                        disabled={toolBusy === busyKey}
                                        onChange={() => void onToggleToolApproval(c, tool)}
                                      />
                                      Require approval
                                    </label>
                                  </div>
                                </div>
                              </li>
                            );
                          })}
                        </ul>
                      )}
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
