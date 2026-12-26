"use client";

import { useState } from "react";
import { errorText, postJSON } from "@/lib/api";
import type { McpInfo } from "@/lib/types";
import SortableTable from "./SortableTable";
import { Tag } from "./Tags";

export default function McpPanel({ info }: { info: McpInfo }) {
  const [busy, setBusy] = useState(false);
  const [rpcOutput, setRpcOutput] = useState<Record<string, unknown> | null>(null);
  const [err, setErr] = useState<string | null>(null);

  async function callRpc(method: string, params: Record<string, unknown> = {}) {
    setBusy(true);
    setErr(null);
    try {
      const res = await postJSON<Record<string, unknown>>("/api/mcp/rpc", {
        method,
        params,
      });
      if (!res.ok) {
        setErr(errorText(res.data, "MCP RPC call failed"));
        return;
      }
      setRpcOutput(res.data as Record<string, unknown>);
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="panel" aria-label="Model Context Protocol server">
      <div className="panel-head">
        <h2>MCP server (Model Context Protocol)</h2>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <span className="count">{info.tools_count} tools · {info.resources_count} resources</span>
          {info.reachable ? <Tag tone="pos">MCP online</Tag> : <Tag tone="neg">MCP offline</Tag>}
        </div>
      </div>
      <p className="panel-note">
        JSON-RPC 2.0 MCP server (<span className="mono">{info.name}</span>
        {info.protocolVersion ? ` · protocol ${info.protocolVersion}` : ""}) exposing guarded skills, plugins, and
        product-rule resources over stdio and authenticated HTTP with RBAC, PII redaction, and HITL enforcement.
      </p>

      {!info.reachable ? (
        <div className="empty-box">
          MCP server is unreachable. Start <span className="mono">ai-service</span> and{" "}
          <span className="mono">backend-rs</span> to inspect or test MCP tools.
        </div>
      ) : (
        <div className="stack-lg">
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <button
              type="button"
              className="btn-ghost"
              disabled={busy}
              onClick={() => void callRpc("initialize")}
            >
              Test initialize
            </button>
            <button
              type="button"
              className="btn-ghost"
              disabled={busy}
              onClick={() => void callRpc("tools/list")}
            >
              List MCP tools
            </button>
            <button
              type="button"
              className="btn-ghost"
              disabled={busy}
              onClick={() =>
                void callRpc("resources/read", { uri: "standly://rules/product-guarantees" })
              }
            >
              Read product rules resource
            </button>
          </div>

          {info.tools.length > 0 ? (
            <SortableTable
              label="MCP server tools"
              rows={info.tools}
              rowKey={(tool) => tool.name}
              defaultSort={{ key: "name", direction: "ascending" }}
              columns={[
                {
                  key: "name",
                  label: "Tool",
                  className: "mono",
                  cellClassName: "cell-name",
                  sortType: "text",
                  sortValue: (tool) => tool.name,
                  render: (tool) => tool.name,
                },
                {
                  key: "access",
                  label: "Access",
                  cellClassName: "cell-nowrap",
                  sortType: "text",
                  sortValue: (tool) => (tool.annotations?.requiresHumanApproval ? "HITL gated" : "Read-only"),
                  render: (tool) =>
                    tool.annotations?.requiresHumanApproval ? (
                      <Tag tone="warn">HITL gated</Tag>
                    ) : (
                      <Tag tone="quiet">Read-only</Tag>
                    ),
                },
                {
                  key: "description",
                  label: "Description",
                  sortType: "text",
                  sortValue: (tool) => tool.description,
                  render: (tool) => tool.description,
                },
              ]}
            />
          ) : null}

          {err ? <div className="callout-warn" role="alert">{err}</div> : null}

          {rpcOutput ? (
            <div className="callout-dashed">
              <div style={{ marginBottom: 8 }}>
                <strong>JSON-RPC 2.0 response</strong>
              </div>
              <pre className="mono" style={{ overflowX: "auto", fontSize: 12, margin: 0 }}>
                {JSON.stringify(rpcOutput, null, 2)}
              </pre>
            </div>
          ) : null}
        </div>
      )}
    </section>
  );
}
