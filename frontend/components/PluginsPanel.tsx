"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { errorText, postJSON } from "@/lib/api";
import type { PluginExecuteResult, PluginManifest } from "@/lib/types";
import SortableTable from "./SortableTable";
import { Tag } from "./Tags";

const SAMPLE_PLUGIN_INPUTS: Record<string, string> = {
  "standup-digest-formatter": JSON.stringify(
    {
      date: "2026-04-20",
      team: "Platform",
      format: "markdown",
      insights: [
        {
          title: "Staging API keys pending",
          severity: "high",
          evidence: [
            {
              update_id: 14,
              employee: "Divya Rao",
              quote: "Still blocked waiting on staging API keys from Vikram.",
            },
          ],
        },
      ],
    },
    null,
    2,
  ),
  "blocker-escalation-relay": JSON.stringify(
    {
      blocker_summary: "Staging API keys have blocked billing tests for 3 days.",
      owner: "Divya Rao",
      days_reported: 3,
      target_channel: "#eng-standups",
      evidence_update_ids: [14, 19],
    },
    null,
    2,
  ),
};

export default function PluginsPanel({
  plugins,
  reachable,
  canManage,
}: {
  plugins: PluginManifest[];
  reachable: boolean;
  canManage: boolean;
}) {
  const router = useRouter();
  const [selectedId, setSelectedId] = useState(plugins[0]?.id ?? "standup-digest-formatter");
  const [inputJson, setInputJson] = useState(
    SAMPLE_PLUGIN_INPUTS[plugins[0]?.id ?? "standup-digest-formatter"] ?? "{}",
  );
  const [running, setRunning] = useState(false);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [result, setResult] = useState<PluginExecuteResult | null>(null);
  const [healthMsg, setHealthMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const selectedPlugin = plugins.find((p) => p.id === selectedId) ?? plugins[0];

  function onSelect(id: string) {
    setSelectedId(id);
    setInputJson(SAMPLE_PLUGIN_INPUTS[id] ?? "{}");
    setResult(null);
    setErr(null);
  }

  async function runPlugin(humanApproved: boolean) {
    setRunning(true);
    setErr(null);
    try {
      let parsed: Record<string, unknown>;
      try {
        parsed = JSON.parse(inputJson) as Record<string, unknown>;
      } catch {
        setErr("Plugin input must be valid JSON.");
        return;
      }
      const res = await postJSON<PluginExecuteResult>(
        `/api/plugins/${encodeURIComponent(selectedId)}/execute`,
        {
          input: parsed,
          human_approved: humanApproved,
        },
      );
      if (!res.ok) {
        setErr(errorText(res.data, "Plugin execution failed"));
        return;
      }
      setResult(res.data as PluginExecuteResult);
    } finally {
      setRunning(false);
    }
  }

  async function onToggle(p: PluginManifest) {
    setRowBusy(p.id);
    setErr(null);
    try {
      const res = await postJSON(`/api/plugins/${encodeURIComponent(p.id)}/toggle`, {
        enabled: !p.enabled,
      });
      if (!res.ok) {
        setErr(errorText(res.data, "Could not update plugin state"));
        return;
      }
      router.refresh();
    } finally {
      setRowBusy(null);
    }
  }

  async function onCheckHealth(p: PluginManifest) {
    setRowBusy(p.id);
    setErr(null);
    try {
      const res = await fetch(`/api/plugins/${encodeURIComponent(p.id)}/health`, {
        credentials: "include",
        cache: "no-store",
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        setErr(errorText(data, `Could not check health for ${p.name}`));
        return;
      }
      const h = data as { ok: boolean; state: string; message: string };
      setHealthMsg(`${p.name}: ${h.ok ? "healthy" : "unhealthy"} (${h.state}) — ${h.message}`);
    } catch {
      setErr(`Could not check health for ${p.name}`);
    } finally {
      setRowBusy(null);
    }
  }

  return (
    <section className="panel" aria-label="Plugins runtime">
      <div className="panel-head">
        <h2>Plugins runtime</h2>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <span className="count">{plugins.length} plugins</span>
          {reachable ? <Tag tone="pos">Runtime online</Tag> : <Tag tone="neg">Runtime offline</Tag>}
        </div>
      </div>
      <p className="panel-note">
        Extensible plugins powered by <span className="mono">standly-extensions</span> with JSON Schema validation,
        lifecycle controls, timeouts, and mandatory human-in-the-loop approval for consequential actions.
      </p>

      {healthMsg ? <div className="callout-dashed">{healthMsg}</div> : null}

      {plugins.length === 0 ? (
        <div className="empty-box">
          No plugins loaded. Start <span className="mono">ai-service</span> and <span className="mono">backend-rs</span>{" "}
          to manage plugins.
        </div>
      ) : (
        <div className="stack-lg">
          <SortableTable
            label="Installed plugins"
            rows={plugins}
            rowKey={(p) => p.id}
            defaultSort={{ key: "name", direction: "ascending" }}
            columns={[
              {
                key: "name",
                label: "Plugin",
                sortType: "text",
                sortValue: (p) => p.name,
                render: (p) => (
                  <>
                    <div className="cell-name" style={{ display: "inline-flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                      <span>{p.name}</span>
                      <Tag tone="quiet">{p.id}</Tag>
                    </div>
                    <div className="cell-sub">{p.description}</div>
                  </>
                ),
              },
              {
                key: "version",
                label: "Version",
                className: "mono",
                sortType: "text",
                sortValue: (p) => p.version,
                render: (p) => `v${p.version}`,
              },
              {
                key: "status",
                label: "Status",
                cellClassName: "cell-nowrap",
                sortType: "text",
                sortValue: (p) => (p.enabled ? "Enabled" : "Disabled"),
                render: (p) => (p.enabled ? <Tag tone="pos">Enabled</Tag> : <Tag tone="neg">Disabled</Tag>),
              },
              {
                key: "approval",
                label: "Approval",
                cellClassName: "cell-nowrap",
                sortType: "text",
                sortValue: (p) => (p.requires_human_approval ? "Human approval required" : "Standard"),
                render: (p) =>
                  p.requires_human_approval ? (
                    <Tag tone="warn">Human approval required</Tag>
                  ) : (
                    <span className="cell-muted">Standard</span>
                  ),
              },
              {
                key: "actions",
                label: "Actions",
                className: "cell-actions",
                sortable: false,
                render: (p) => (
                  <div className="cell-actions-row">
                    <button
                      type="button"
                      className="btn-ghost btn-sm"
                      disabled={rowBusy === p.id}
                      onClick={() => void onCheckHealth(p)}
                    >
                      Health
                    </button>
                    {canManage ? (
                      <button
                        type="button"
                        className="btn-ghost btn-sm"
                        disabled={rowBusy === p.id}
                        onClick={() => void onToggle(p)}
                      >
                        {p.enabled ? "Disable" : "Enable"}
                      </button>
                    ) : null}
                    <button
                      type="button"
                      className={selectedId === p.id ? "btn-ink btn-sm" : "btn-ghost btn-sm"}
                      onClick={() => onSelect(p.id)}
                    >
                      {selectedId === p.id ? "Selected" : "Inspect"}
                    </button>
                  </div>
                ),
              },
            ]}
          />

          <form
            className="stack-lg"
            onSubmit={(ev) => {
              ev.preventDefault();
              void runPlugin(false);
            }}
          >
            <label className="field-label">
              Run plugin <span className="mono">{selectedId}</span> (JSON input)
              <textarea
                rows={6}
                className="mono"
                value={inputJson}
                onChange={(e) => setInputJson(e.target.value)}
              />
            </label>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <button
                type="submit"
                className="btn-ink"
                disabled={running || !reachable || !selectedPlugin?.enabled}
              >
                {running ? "Running…" : `Run ${selectedId}`}
              </button>
            </div>
          </form>

          {err ? <div className="callout-warn" role="alert">{err}</div> : null}

          {result?.approval_required && result.approval_proposal ? (
            <div className="callout-warn" role="status">
              <p style={{ margin: "0 0 8px" }}>
                <strong>Human approval required:</strong> {result.approval_proposal.summary}
              </p>
              <p style={{ margin: "0 0 10px", fontSize: 13 }}>{result.approval_proposal.reason}</p>
              <button
                type="button"
                className="btn-ink"
                disabled={running}
                onClick={() => void runPlugin(true)}
              >
                Approve &amp; execute as signed-in lead
              </button>
            </div>
          ) : null}

          {result && !result.approval_required ? (
            <div className="callout-dashed">
              <div style={{ marginBottom: 8 }}>
                <strong>{result.plugin_id}</strong> v{result.version} ·{" "}
                <span className="mono">{result.duration_ms.toFixed(1)} ms</span>
              </div>
              <pre className="mono" style={{ overflowX: "auto", fontSize: 12, margin: 0 }}>
                {JSON.stringify(result.output, null, 2)}
              </pre>
            </div>
          ) : null}
        </div>
      )}
    </section>
  );
}
