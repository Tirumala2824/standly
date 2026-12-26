"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { deleteJSON, errorText, patchJSON, postJSON } from "@/lib/api";
import type { McpPolicyInfo, McpServerView, McpToolView } from "@/lib/types";
import SortableTable from "./SortableTable";
import { Tag } from "./Tags";

export default function McpServersPanel({
  servers,
  policy,
}: {
  servers: McpServerView[];
  policy: McpPolicyInfo;
}) {
  const router = useRouter();
  const [name, setName] = useState("");
  const [transport, setTransport] = useState<"streamable_http" | "stdio">("streamable_http");
  const [url, setUrl] = useState("");
  const [command, setCommand] = useState("");
  const [argsText, setArgsText] = useState("");
  const [envKeysText, setEnvKeysText] = useState("");
  const [secretKey, setSecretKey] = useState("bearer_token");
  const [secretValue, setSecretValue] = useState("");
  const [timeoutMs, setTimeoutMs] = useState(String(policy.default_timeout_ms || 15000));
  const [defaultPermission, setDefaultPermission] = useState("skills:run");
  const [requireApprovalForWrites, setRequireApprovalForWrites] = useState(
    policy.require_approval_writes_default ?? true,
  );
  const [busy, setBusy] = useState(false);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  async function onCreate(ev: React.FormEvent) {
    ev.preventDefault();
    setBusy(true);
    setMsg(null);
    try {
      const secrets: Record<string, string> = {};
      if (secretKey.trim() && secretValue.trim()) {
        secrets[secretKey.trim()] = secretValue.trim();
      }
      const args = argsText
        .split(/\s+/)
        .map((s) => s.trim())
        .filter(Boolean);
      const env_keys = envKeysText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);

      const res = await postJSON<{ server: McpServerView }>("/api/mcp/servers", {
        name: name.trim(),
        transport,
        enabled: true,
        url: transport === "streamable_http" ? url.trim() : null,
        command: transport === "stdio" ? command.trim() : null,
        args: transport === "stdio" ? args : [],
        env_keys: transport === "stdio" ? env_keys : [],
        secrets,
        timeout_ms: Number(timeoutMs) || policy.default_timeout_ms,
        default_permission: defaultPermission,
        require_approval_for_writes: requireApprovalForWrites,
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not register MCP server") });
        return;
      }
      setMsg({
        kind: "ok",
        text: `Registered MCP server "${name.trim()}" (${transport}). Click Test to run initialize handshake and discover tools.`,
      });
      setName("");
      setUrl("");
      setCommand("");
      setArgsText("");
      setEnvKeysText("");
      setSecretValue("");
      router.refresh();
    } finally {
      setBusy(false);
    }
  }

  async function onTest(server: McpServerView) {
    setRowBusy(server.id);
    setMsg(null);
    try {
      const res = await postJSON<{ result: { ok: boolean; message: string; tools_discovered?: number } }>(
        `/api/mcp/servers/${encodeURIComponent(server.id)}/test`,
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "MCP connection test failed") });
        return;
      }
      const result = "result" in res.data ? res.data.result : null;
      setMsg({
        kind: result?.ok ? "ok" : "err",
        text: result ? `${server.name}: ${result.message}` : "MCP test completed.",
      });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onRefresh(server: McpServerView) {
    setRowBusy(server.id);
    setMsg(null);
    try {
      const res = await postJSON<{ server: McpServerView }>(
        `/api/mcp/servers/${encodeURIComponent(server.id)}/refresh`,
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not refresh MCP capabilities") });
        return;
      }
      const updated = "server" in res.data ? res.data.server : null;
      setMsg({
        kind: "ok",
        text: `Refreshed ${server.name}: ${updated?.tools.length ?? 0} tools, ${updated?.resources.length ?? 0} resources, ${updated?.prompts.length ?? 0} prompts.`,
      });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onToggleEnabled(server: McpServerView) {
    setRowBusy(server.id);
    setMsg(null);
    try {
      const res = await patchJSON(`/api/mcp/servers/${encodeURIComponent(server.id)}`, {
        enabled: !server.enabled,
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not update MCP server") });
        return;
      }
      setMsg({ kind: "ok", text: `${server.name} ${!server.enabled ? "enabled" : "disabled"}.` });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onToggleToolApproval(server: McpServerView, tool: McpToolView) {
    const key = `${server.id}:${tool.name}`;
    setRowBusy(key);
    setMsg(null);
    try {
      const res = await patchJSON(
        `/api/mcp/servers/${encodeURIComponent(server.id)}/tools/${encodeURIComponent(tool.name)}/policy`,
        { require_approval: !tool.require_approval },
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not update tool policy") });
        return;
      }
      setMsg({
        kind: "ok",
        text: `Tool ${tool.name} on ${server.name}: human approval ${!tool.require_approval ? "required" : "optional"}.`,
      });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onDelete(server: McpServerView) {
    setRowBusy(server.id);
    setMsg(null);
    try {
      const res = await deleteJSON(`/api/mcp/servers/${encodeURIComponent(server.id)}`);
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not delete MCP server") });
        return;
      }
      setMsg({ kind: "ok", text: `Removed MCP server ${server.name}.` });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  return (
    <div className="stack-lg">
      {msg ? (
        <div role="status" aria-live="polite" className={msg.kind === "err" ? "callout-warn" : "callout-dashed"}>
          {msg.text}
        </div>
      ) : null}

      <section className="panel">
        <div className="panel-head">
          <h2>Register MCP server</h2>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <Tag tone="quiet">Streamable HTTP &amp; stdio</Tag>
            {policy.stdio_allowlist_configured ? (
              <Tag tone="pos">stdio allowlist active</Tag>
            ) : (
              <Tag tone="quiet">stdio disabled (empty allowlist)</Tag>
            )}
          </div>
        </div>
        <p className="panel-note">
          Connect external Model Context Protocol (MCP) tool servers through the Rust gateway. Secrets are encrypted at
          rest with ChaCha20-Poly1305 or referenced via <span className="mono">env:VAR_NAME</span>. Every tool call
          enforces JSON Schema validation, per-tool RBAC, human-in-the-loop approvals, timeouts (max{" "}
          <span className="mono">{policy.max_timeout_ms}ms</span>), and <span className="mono">audit_log</span>{" "}
          entries.
        </p>

        <form className="stack-lg" onSubmit={(ev) => void onCreate(ev)}>
          <div className="form-grid">
            <label className="field-label">
              Server display name
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="e.g. Linear MCP or Internal Runbooks"
                required
              />
            </label>

            <label className="field-label">
              Transport
              <select
                value={transport}
                onChange={(e) => setTransport(e.target.value as "streamable_http" | "stdio")}
              >
                <option value="streamable_http">Streamable HTTP</option>
                <option value="stdio">stdio (allowlisted executable)</option>
              </select>
            </label>

            {transport === "streamable_http" ? (
              <label className="field-label">
                MCP endpoint URL
                <input
                  type="url"
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="https://mcp.example.com/mcp"
                  required
                />
              </label>
            ) : (
              <>
                <label className="field-label">
                  Executable command (allowlisted)
                  <input
                    value={command}
                    onChange={(e) => setCommand(e.target.value)}
                    placeholder="python3"
                    required
                  />
                </label>
                <label className="field-label">
                  Arguments (space-separated)
                  <input
                    value={argsText}
                    onChange={(e) => setArgsText(e.target.value)}
                    placeholder="-m my_mcp_server"
                  />
                </label>
                <label className="field-label">
                  Allowed host env keys (comma-separated)
                  <input
                    value={envKeysText}
                    onChange={(e) => setEnvKeysText(e.target.value)}
                    placeholder="MCP_WORKSPACE"
                  />
                </label>
              </>
            )}

            <label className="field-label">
              Secret key name
              <input
                value={secretKey}
                onChange={(e) => setSecretKey(e.target.value)}
                placeholder="bearer_token"
              />
            </label>

            <label className="field-label">
              Secret value (encrypted at rest)
              <input
                type="password"
                value={secretValue}
                onChange={(e) => setSecretValue(e.target.value)}
                placeholder="token or env:MCP_API_TOKEN"
              />
            </label>

            <label className="field-label">
              Default RBAC permission
              <select value={defaultPermission} onChange={(e) => setDefaultPermission(e.target.value)}>
                <option value="skills:run">skills:run</option>
                <option value="connectors:manage">connectors:manage</option>
                <option value="commitments:verify">commitments:verify</option>
                <option value="calls:initiate">calls:initiate</option>
              </select>
            </label>

            <label className="field-label">
              Per-call timeout (ms)
              <input
                type="number"
                min={500}
                max={policy.max_timeout_ms}
                value={timeoutMs}
                onChange={(e) => setTimeoutMs(e.target.value)}
              />
            </label>
          </div>

          <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 14 }}>
            <input
              type="checkbox"
              checked={requireApprovalForWrites}
              onChange={(e) => setRequireApprovalForWrites(e.target.checked)}
            />
            Require human approval in the action queue for mutating / write tools
          </label>

          <div>
            <button type="submit" className="btn-ink" disabled={busy}>
              {busy ? "Registering…" : "Register MCP server"}
            </button>
          </div>
        </form>
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2 id="mcp-servers-h">Registered MCP servers</h2>
          <span className="count">{servers.length}</span>
        </div>

        {servers.length === 0 ? (
          <div className="empty-box">
            No external MCP servers registered yet. Register a Streamable HTTP or allowlisted stdio MCP server above to
            discover tools, resources, and prompts.
          </div>
        ) : (
          <SortableTable
            labelledBy="mcp-servers-h"
            rows={servers}
            rowKey={(s) => s.id}
            defaultSort={{ key: "name", direction: "ascending" }}
            columns={[
              {
                key: "name",
                label: "Server",
                sortType: "text",
                sortValue: (s) => s.name,
                render: (s) => (
                  <>
                    <div className="cell-name" style={{ display: "inline-flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                      <span>{s.name}</span>
                      {s.protocol_version ? <Tag tone="quiet">MCP {s.protocol_version}</Tag> : null}
                    </div>
                    <div className="cell-sub">
                      {s.transport === "streamable_http"
                        ? s.url
                        : [s.command, ...s.args].filter(Boolean).join(" ")}
                    </div>
                    {Object.keys(s.secrets).length > 0 ? (
                      <div className="cell-sub">
                        Secrets:{" "}
                        {Object.entries(s.secrets)
                          .map(([k, v]) => `${k}=${v}`)
                          .join(" · ")}
                      </div>
                    ) : null}
                    {s.last_test_message ? (
                      <div className="cell-sub">
                        Last test ({s.last_tested_at ?? "—"}): {s.last_test_message}
                      </div>
                    ) : null}
                  </>
                ),
              },
              {
                key: "transport",
                label: "Transport",
                cellClassName: "cell-nowrap",
                sortType: "text",
                sortValue: (s) => s.transport,
                render: (s) => <Tag tone="quiet">{s.transport}</Tag>,
              },
              {
                key: "status",
                label: "Status",
                cellClassName: "cell-nowrap",
                sortType: "text",
                sortValue: (s) => `${s.enabled ? "Enabled" : "Disabled"} ${s.last_test_ok === true ? "Healthy" : s.last_test_ok === false ? "Test failed" : ""}`,
                render: (s) => (
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                    {s.enabled ? <Tag tone="pos">Enabled</Tag> : <Tag tone="neg">Disabled</Tag>}
                    {s.last_test_ok === true ? <Tag tone="pos">Healthy</Tag> : null}
                    {s.last_test_ok === false ? <Tag tone="neg">Test failed</Tag> : null}
                  </span>
                ),
              },
              {
                key: "policy",
                label: "Policy",
                className: "mono",
                sortType: "number",
                sortValue: (s) => s.timeout_ms,
                render: (s) => (
                  <>
                    <div>{s.default_permission}</div>
                    <div className="cell-sub">
                      {s.timeout_ms}ms · writes {s.require_approval_for_writes ? "approval required" : "optional"}
                    </div>
                  </>
                ),
              },
              {
                key: "tools",
                label: "Tools",
                className: "num mono",
                sortType: "number",
                sortValue: (s) => s.tools.length,
                defaultDirection: "descending",
                render: (s) => s.tools.length,
              },
              {
                key: "actions",
                label: "Actions",
                className: "cell-actions",
                sortable: false,
                render: (s) => (
                  <div className="cell-actions-row">
                    <button
                      type="button"
                      className="btn-ghost btn-sm"
                      disabled={rowBusy === s.id}
                      onClick={() => void onTest(s)}
                    >
                      {rowBusy === s.id ? "Testing…" : "Test"}
                    </button>
                    <button
                      type="button"
                      className="btn-ghost btn-sm"
                      disabled={rowBusy === s.id}
                      onClick={() => void onRefresh(s)}
                    >
                      Refresh
                    </button>
                    <button
                      type="button"
                      className="btn-ghost btn-sm"
                      disabled={rowBusy === s.id}
                      onClick={() => void onToggleEnabled(s)}
                    >
                      {s.enabled ? "Disable" : "Enable"}
                    </button>
                    <button
                      type="button"
                      className="btn-ghost btn-sm"
                      disabled={rowBusy === s.id}
                      onClick={() => void onDelete(s)}
                    >
                      Remove
                    </button>
                  </div>
                ),
              },
            ]}
            renderExpandedRow={(s) => {
              if (s.tools.length === 0) return null;
              return (
                <div>
                  <div className="side-sub" style={{ marginBottom: 8 }}>
                    Discovered tools (<span className="mono">{s.tools.length}</span>)
                    {s.resources.length > 0 ? ` · ${s.resources.length} resources` : ""}
                    {s.prompts.length > 0 ? ` · ${s.prompts.length} prompts` : ""}
                  </div>
                  <SortableTable
                    label={`Discovered tools for ${s.name}`}
                    className="table-nested"
                    rows={s.tools}
                    rowKey={(t) => t.name}
                    defaultSort={{ key: "name", direction: "ascending" }}
                    columns={[
                      {
                        key: "name",
                        label: "Tool",
                        sortType: "text",
                        sortValue: (t) => t.name,
                        render: (t) => (
                          <>
                            <div className="mono cell-name">{t.name}</div>
                            {t.description ? <div className="cell-sub">{t.description}</div> : null}
                          </>
                        ),
                      },
                      {
                        key: "permission",
                        label: "Permission",
                        cellClassName: "cell-nowrap",
                        sortType: "text",
                        sortValue: (t) => t.required_permission,
                        render: (t) => <Tag tone="quiet">{t.required_permission}</Tag>,
                      },
                      {
                        key: "mode",
                        label: "Mode",
                        cellClassName: "cell-nowrap",
                        sortType: "text",
                        sortValue: (t) => (t.is_mutating ? "Write" : "Read"),
                        render: (t) => (t.is_mutating ? <Tag tone="warn">Write</Tag> : <Tag tone="quiet">Read</Tag>),
                      },
                      {
                        key: "approval",
                        label: "Approval",
                        cellClassName: "cell-nowrap",
                        sortType: "text",
                        sortValue: (t) => (t.require_approval ? "Approval required" : "Auto-run"),
                        render: (t) =>
                          t.require_approval ? (
                            <Tag tone="warn">Approval required</Tag>
                          ) : (
                            <Tag tone="pos">Auto-run</Tag>
                          ),
                      },
                      {
                        key: "actions",
                        label: "Actions",
                        className: "cell-actions",
                        sortable: false,
                        render: (t: McpToolView) => {
                          const busyKey = `${s.id}:${t.name}`;
                          return (
                            <button
                              type="button"
                              className="btn-ghost btn-sm"
                              disabled={rowBusy === busyKey}
                              onClick={() => void onToggleToolApproval(s, t)}
                            >
                              {t.require_approval ? "Allow auto-run" : "Require approval"}
                            </button>
                          );
                        },
                      },
                    ]}
                  />
                </div>
              );
            }}
          />
        )}
      </section>
    </div>
  );
}
