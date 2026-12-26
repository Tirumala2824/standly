"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { deleteJSON, errorText, patchJSON, postJSON } from "@/lib/api";
import type { McpServerView, McpTestResult } from "@/lib/types";
import { Tag } from "./Tags";

export default function McpServersPanel({ servers }: { servers: McpServerView[] }) {
  const router = useRouter();
  const [name, setName] = useState("");
  const [transport, setTransport] = useState<"streamable_http" | "stdio">("streamable_http");
  const [endpointUrl, setEndpointUrl] = useState("");
  const [command, setCommand] = useState("npx");
  const [argsText, setArgsText] = useState("");
  const [timeoutSeconds, setTimeoutSeconds] = useState("30");
  const [approvalToolsText, setApprovalToolsText] = useState("");
  const [secretKey, setSecretKey] = useState("bearer_token");
  const [secretValue, setSecretValue] = useState("");
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  async function onCreate(ev: React.FormEvent) {
    ev.preventDefault();
    setBusy(true);
    setMsg(null);
    try {
      const args = argsText
        .split(/\s+/)
        .map((s) => s.trim())
        .filter(Boolean);
      const approvalTools = approvalToolsText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      const secrets: Record<string, string> = {};
      if (secretKey.trim() && secretValue.trim()) {
        secrets[secretKey.trim()] = secretValue.trim();
      }

      const payload: Record<string, unknown> = {
        name: name.trim(),
        transport,
        enabled: true,
        timeout_seconds: Math.max(1, Number.parseInt(timeoutSeconds, 10) || 30),
        approval_required_tools: approvalTools,
        secrets,
      };
      if (transport === "streamable_http") {
        payload.endpoint_url = endpointUrl.trim();
      } else {
        payload.command = command.trim();
        payload.args = args;
      }

      const res = await postJSON<{ server: McpServerView }>("/api/mcp/servers", payload);
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not save MCP server") });
        return;
      }
      setMsg({
        kind: "ok",
        text: `Saved MCP server "${name.trim()}" (secrets encrypted at rest with ChaCha20-Poly1305).`,
      });
      setName("");
      setEndpointUrl("");
      setArgsText("");
      setApprovalToolsText("");
      setSecretValue("");
      router.refresh();
    } finally {
      setBusy(false);
    }
  }

  async function onTest(srv: McpServerView) {
    setRowBusy(srv.id);
    setMsg(null);
    try {
      const res = await postJSON<{ result: McpTestResult; server: McpServerView }>(
        `/api/mcp/servers/${encodeURIComponent(srv.id)}/test`,
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "MCP connection test failed") });
        return;
      }
      const result = "result" in res.data ? res.data.result : null;
      setMsg({
        kind: result?.ok ? "ok" : "err",
        text: result ? `${srv.name}: ${result.message}` : "MCP test completed.",
      });
      if (result?.ok) {
        setExpandedId(srv.id);
      }
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onToggle(srv: McpServerView) {
    setRowBusy(srv.id);
    setMsg(null);
    try {
      const res = await patchJSON(`/api/mcp/servers/${encodeURIComponent(srv.id)}`, {
        enabled: !srv.enabled,
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not update MCP server") });
        return;
      }
      setMsg({ kind: "ok", text: `${srv.name} ${!srv.enabled ? "enabled" : "disabled"}.` });
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onDelete(srv: McpServerView) {
    setRowBusy(srv.id);
    setMsg(null);
    try {
      const res = await deleteJSON(`/api/mcp/servers/${encodeURIComponent(srv.id)}`);
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not remove MCP server") });
        return;
      }
      setMsg({ kind: "ok", text: `Removed MCP server ${srv.name}.` });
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
          <h2>Add MCP server</h2>
          <span className="count">Streamable HTTP · stdio</span>
        </div>
        <p className="panel-note">
          Connect external Model Context Protocol (MCP) servers through the official Python{" "}
          <span className="mono">mcp</span> SDK bridge in <span className="mono">ai-service</span>. Credentials are
          encrypted at rest in <span className="mono">backend-rs</span> (or referenced via{" "}
          <span className="mono">env:VAR_NAME</span>) and never returned in plaintext.
        </p>

        <form className="stack-lg" onSubmit={(ev) => void onCreate(ev)}>
          <div className="form-grid">
            <label className="field-label">
              Server name
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="GitHub MCP — Engineering"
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
                <option value="stdio">stdio (allowlisted local process)</option>
              </select>
            </label>

            {transport === "streamable_http" ? (
              <label className="field-label">
                Endpoint URL
                <input
                  type="url"
                  value={endpointUrl}
                  onChange={(e) => setEndpointUrl(e.target.value)}
                  placeholder="https://mcp.example.com/mcp"
                  required
                />
              </label>
            ) : (
              <>
                <label className="field-label">
                  Command (allowlisted)
                  <input
                    value={command}
                    onChange={(e) => setCommand(e.target.value)}
                    placeholder="npx, uvx, node, or python3"
                    required
                  />
                </label>
                <label className="field-label">
                  Arguments (space-separated)
                  <input
                    value={argsText}
                    onChange={(e) => setArgsText(e.target.value)}
                    placeholder="-y @modelcontextprotocol/server-filesystem /data"
                  />
                </label>
              </>
            )}

            <label className="field-label">
              Timeout (seconds)
              <input
                type="number"
                min={1}
                max={120}
                value={timeoutSeconds}
                onChange={(e) => setTimeoutSeconds(e.target.value)}
              />
            </label>

            <label className="field-label">
              Approval-required tools (comma-separated or *)
              <input
                value={approvalToolsText}
                onChange={(e) => setApprovalToolsText(e.target.value)}
                placeholder="deploy_prod, delete_issue (optional)"
              />
            </label>

            <label className="field-label">
              Secret key (optional)
              <input
                value={secretKey}
                onChange={(e) => setSecretKey(e.target.value)}
                placeholder="bearer_token, api_key, or header:X-Auth"
              />
            </label>

            <label className="field-label">
              Secret value (encrypted at rest)
              <input
                type="password"
                value={secretValue}
                onChange={(e) => setSecretValue(e.target.value)}
                placeholder="secret or env:MCP_API_KEY"
              />
            </label>
          </div>

          <div>
            <button type="submit" className="btn-ink" disabled={busy}>
              {busy ? "Saving…" : "Save MCP server"}
            </button>
          </div>
        </form>
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>Configured MCP servers</h2>
          <span className="count">{servers.length}</span>
        </div>
        {servers.length === 0 ? (
          <div className="empty-box">
            No MCP servers configured yet. Add a Streamable HTTP or allowlisted stdio MCP server above, then click{" "}
            <strong>Test</strong> to negotiate capabilities and inspect discovered tools.
          </div>
        ) : (
          <ul className="side-list">
            {servers.map((srv) => {
              const isExpanded = expandedId === srv.id;
              return (
                <li key={srv.id}>
                  <div className="side-row" style={{ gap: 12, flexWrap: "wrap" }}>
                    <div>
                      <span className="side-title">
                        {srv.name} <Tag tone="quiet">{srv.transport}</Tag>{" "}
                        {srv.enabled ? <Tag tone="pos">Enabled</Tag> : <Tag tone="neg">Disabled</Tag>}
                        {srv.last_test_ok === true ? <Tag tone="pos">Healthy</Tag> : null}
                        {srv.last_test_ok === false ? <Tag tone="neg">Test failed</Tag> : null}
                        {srv.last_test_ok === null ? <Tag tone="quiet">Untested</Tag> : null}
                      </span>
                      <span className="side-sub">
                        {srv.transport === "streamable_http" ? (
                          <>
                            Endpoint: <span className="mono">{srv.endpoint_url ?? "—"}</span>
                          </>
                        ) : (
                          <>
                            Command:{" "}
                            <span className="mono">
                              {srv.command ?? "—"} {srv.args.join(" ")}
                            </span>
                          </>
                        )}{" "}
                        · Timeout: <span className="mono">{srv.timeout_seconds}s</span> · Tools:{" "}
                        <span className="mono">{srv.discovered_tools.length}</span>
                      </span>
                      {srv.approval_required_tools.length > 0 ? (
                        <span className="side-sub">
                          Human approval required:{" "}
                          <span className="mono">{srv.approval_required_tools.join(", ")}</span>
                        </span>
                      ) : null}
                      {Object.keys(srv.secrets).length > 0 ? (
                        <span className="side-sub">
                          Secrets:{" "}
                          {Object.entries(srv.secrets)
                            .map(([k, v]) => `${k}=${v}`)
                            .join(" · ")}
                        </span>
                      ) : null}
                      {srv.last_test_message ? (
                        <span className="side-sub">
                          Last test ({srv.last_tested_at ?? "—"}): {srv.last_test_message}
                        </span>
                      ) : null}
                    </div>

                    <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        disabled={rowBusy === srv.id}
                        onClick={() => void onTest(srv)}
                      >
                        {rowBusy === srv.id ? "Testing…" : "Test & discover"}
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        onClick={() => setExpandedId(isExpanded ? null : srv.id)}
                      >
                        {isExpanded
                          ? "Hide tools"
                          : `Tools (${srv.discovered_tools.length})`}
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        disabled={rowBusy === srv.id}
                        onClick={() => void onToggle(srv)}
                      >
                        {srv.enabled ? "Disable" : "Enable"}
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost"
                        disabled={rowBusy === srv.id}
                        onClick={() => void onDelete(srv)}
                      >
                        Remove
                      </button>
                    </div>
                  </div>

                  {isExpanded ? (
                    <div className="callout-dashed" style={{ marginTop: 12 }}>
                      {srv.discovered_tools.length === 0 ? (
                        <p className="panel-note" style={{ margin: 0 }}>
                          No tools discovered yet. Run <strong>Test &amp; discover</strong> to negotiate capabilities.
                        </p>
                      ) : (
                        <ul className="side-list">
                          {srv.discovered_tools.map((tool) => (
                            <li key={tool.name}>
                              <div>
                                <span className="side-title mono">{tool.name}</span>
                                {tool.description ? (
                                  <span className="side-sub">{tool.description}</span>
                                ) : null}
                                {tool.input_schema ? (
                                  <span className="side-sub mono">
                                    Schema: {JSON.stringify(tool.input_schema)}
                                  </span>
                                ) : null}
                              </div>
                            </li>
                          ))}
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
