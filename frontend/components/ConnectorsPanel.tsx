"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { clientGetJSON, deleteJSON, errorText, patchJSON, postJSON } from "@/lib/api";
import type {
  ConnectorApprovalState,
  ConnectorApprovalView,
  ConnectorCatalogEntry,
  ConnectorDispatchResponse,
  ConnectorView,
} from "@/lib/types";
import { Tag, type Tone } from "./Tags";

function approvalStateTone(state: ConnectorApprovalState): Tone {
  if (state === "pending") return "warn";
  if (state === "approved") return "pos";
  if (state === "rejected") return "neg";
  return "quiet";
}

function approvalPayloadPreview(payload: Record<string, unknown>): string {
  if (typeof payload.text === "string" && payload.text.trim()) {
    return payload.text;
  }
  return JSON.stringify(payload, null, 2);
}

export default function ConnectorsPanel({
  connectors,
  catalog,
  initialApprovals = {},
  canManage = true,
  canApprove = false,
  canDispatch = false,
}: {
  connectors: ConnectorView[];
  catalog: ConnectorCatalogEntry[];
  initialApprovals?: Record<string, ConnectorApprovalView[]>;
  canManage?: boolean;
  canApprove?: boolean;
  canDispatch?: boolean;
}) {
  const router = useRouter();
  const [kind, setKind] = useState(catalog[0]?.kind ?? "slack");
  const [name, setName] = useState("");
  const [configValues, setConfigValues] = useState<Record<string, string>>({});
  const [secretValues, setSecretValues] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const [approvalsOverrides, setApprovalsOverrides] = useState<
    Record<string, ConnectorApprovalView[]>
  >({});
  const [expandedApprovals, setExpandedApprovals] = useState<Record<string, boolean>>({});
  const [loadingApprovals, setLoadingApprovals] = useState<Record<string, boolean>>({});
  const [approvalBusy, setApprovalBusy] = useState<string | null>(null);
  const [decisionNotes, setDecisionNotes] = useState<Record<string, string>>({});

  const selectedSpec = catalog.find((c) => c.kind === kind) ?? catalog[0];

  function onKindChange(nextKind: string) {
    setKind(nextKind);
    setConfigValues({});
    setSecretValues({});
  }

  async function refreshApprovals(connectorId: string) {
    setLoadingApprovals((prev) => ({ ...prev, [connectorId]: true }));
    try {
      const res = await clientGetJSON<{ approvals: ConnectorApprovalView[] }>(
        `/api/connectors/${encodeURIComponent(connectorId)}/approvals`,
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not load connector approvals") });
        return;
      }
      const list = "approvals" in res.data ? res.data.approvals : [];
      setApprovalsOverrides((prev) => ({ ...prev, [connectorId]: list }));
    } finally {
      setLoadingApprovals((prev) => ({ ...prev, [connectorId]: false }));
    }
  }

  async function onToggleApprovals(connectorId: string) {
    const nextOpen = !expandedApprovals[connectorId];
    setExpandedApprovals((prev) => ({ ...prev, [connectorId]: nextOpen }));
    if (nextOpen) {
      await refreshApprovals(connectorId);
    }
  }

  async function onDecideApproval(
    conn: ConnectorView,
    approval: ConnectorApprovalView,
    decision: "approved" | "rejected",
  ) {
    setApprovalBusy(approval.id);
    setMsg(null);
    try {
      const note = (decisionNotes[approval.id] ?? "").trim();
      const res = await postJSON<{ approval: ConnectorApprovalView }>(
        `/api/connectors/${encodeURIComponent(conn.id)}/approvals/${encodeURIComponent(approval.id)}/decide`,
        {
          decision,
          note: note ? note : null,
        },
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not record approval decision") });
        return;
      }
      const updated = "approval" in res.data ? res.data.approval : null;
      if (updated) {
        setApprovalsOverrides((prev) => {
          const current = prev[conn.id] ?? initialApprovals[conn.id] ?? [];
          return {
            ...prev,
            [conn.id]: current.map((item) => (item.id === updated.id ? updated : item)),
          };
        });
      }
      setDecisionNotes((prev) => {
        const next = { ...prev };
        delete next[approval.id];
        return next;
      });
      setMsg({
        kind: "ok",
        text: `${conn.name}: ${decision === "approved" ? "Approved" : "Rejected"} dispatch request ${approval.id}.`,
      });
      router.refresh();
    } finally {
      setApprovalBusy(null);
    }
  }

  async function onSendApprovedDispatch(conn: ConnectorView, approval: ConnectorApprovalView) {
    setApprovalBusy(approval.id);
    setMsg(null);
    try {
      const res = await postJSON<ConnectorDispatchResponse>(
        `/api/connectors/${encodeURIComponent(conn.id)}/dispatch`,
        {
          event: approval.event,
          payload: approval.payload,
          approval_id: approval.id,
        },
      );
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not send approved dispatch") });
        return;
      }
      const result = "result" in res.data ? res.data.result : null;
      setMsg({
        kind: result?.delivered ? "ok" : "err",
        text: result
          ? `${conn.name} (${approval.id}): ${result.message}`
          : `${conn.name}: Dispatch completed.`,
      });
      await refreshApprovals(conn.id);
      router.refresh();
    } finally {
      setApprovalBusy(null);
    }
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

  return (
    <div className="stack-lg">
      {msg ? (
        <div role="status" aria-live="polite" className={msg.kind === "err" ? "callout-warn" : "callout-dashed"}>
          {msg.text}
        </div>
      ) : null}

      {canManage ? (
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
      ) : null}

      <section className="panel">
        <div className="panel-head">
          <h2>Configured connectors</h2>
          <span className="count">{connectors.length}</span>
        </div>
        {connectors.length === 0 ? (
          <div className="empty-box">
            No connectors configured yet.
            {canManage ? " Add Slack, GitHub, Linear/Jira, Bolna Voice, or an Outbound Webhook above." : ""}
          </div>
        ) : (
          <ul className="side-list">
            {connectors.map((c) => {
              const approvals = approvalsOverrides[c.id] ?? initialApprovals[c.id] ?? [];
              const pendingCount = approvals.filter((a) => a.state === "pending").length;
              const approvedCount = approvals.filter((a) => a.state === "approved").length;
              const isExpanded = Boolean(expandedApprovals[c.id]);
              const isLoadingApprovals = Boolean(loadingApprovals[c.id]);

              return (
                <li key={c.id}>
                  <div className="side-row" style={{ gap: 12, flexWrap: "wrap" }}>
                    <div>
                      <span className="side-title">
                        {c.name} <Tag tone="quiet">{c.kind}</Tag>{" "}
                        {c.enabled ? <Tag tone="pos">Enabled</Tag> : <Tag tone="neg">Disabled</Tag>}
                        {c.require_approval !== false ? (
                          <Tag tone="warn">Approval required</Tag>
                        ) : (
                          <Tag tone="quiet">Direct dispatch</Tag>
                        )}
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
                        className="btn-ghost btn-sm"
                        aria-expanded={isExpanded}
                        aria-controls={`approvals-${c.id}`}
                        onClick={() => void onToggleApprovals(c.id)}
                      >
                        Approval queue
                        {pendingCount > 0
                          ? ` (${pendingCount} pending)`
                          : approvedCount > 0
                            ? ` (${approvedCount} ready)`
                            : approvals.length > 0
                              ? ` (${approvals.length})`
                              : ""}
                      </button>
                      {canManage ? (
                        <>
                          <button
                            type="button"
                            className="btn-ghost btn-sm"
                            disabled={rowBusy === c.id}
                            onClick={() => void onTest(c)}
                          >
                            {rowBusy === c.id ? "Testing…" : "Test"}
                          </button>
                          <button
                            type="button"
                            className="btn-ghost btn-sm"
                            disabled={rowBusy === c.id}
                            onClick={() => void onToggle(c)}
                          >
                            {c.enabled ? "Disable" : "Enable"}
                          </button>
                          <button
                            type="button"
                            className="btn-ghost btn-sm"
                            disabled={rowBusy === c.id}
                            onClick={() => void onDelete(c)}
                          >
                            Remove
                          </button>
                        </>
                      ) : null}
                    </div>
                  </div>

                  {isExpanded ? (
                    <div id={`approvals-${c.id}`} className="approval-queue">
                      <div className="approval-queue-head">
                        <span className="side-title">
                          Dispatch approvals ({approvals.length})
                        </span>
                        <button
                          type="button"
                          className="btn-ghost btn-sm"
                          disabled={isLoadingApprovals}
                          onClick={() => void refreshApprovals(c.id)}
                        >
                          {isLoadingApprovals ? "Refreshing…" : "Refresh"}
                        </button>
                      </div>

                      {approvals.length === 0 ? (
                        <p className="explain" style={{ marginTop: 0 }}>
                          No dispatch approval requests recorded for this connector yet.
                        </p>
                      ) : (
                        <ul className="approval-list">
                          {approvals.map((approval) => {
                            const isBusy = approvalBusy === approval.id;
                            return (
                              <li key={approval.id} className="approval-item">
                                <div className="approval-item-top">
                                  <div className="approval-item-meta">
                                    <Tag tone={approvalStateTone(approval.state)}>{approval.state}</Tag>
                                    <span className="mono">{approval.event}</span>
                                    <span className="mono">{approval.id}</span>
                                    <span>Requested by {approval.requested_by}</span>
                                    <span className="mono">{approval.created_at}</span>
                                  </div>
                                </div>

                                <pre className="approval-payload">
                                  {approvalPayloadPreview(approval.payload)}
                                </pre>

                                {approval.decided_by ? (
                                  <p className="explain" style={{ marginTop: 0 }}>
                                    Decided by {approval.decided_by}
                                    {approval.decided_at ? ` at ${approval.decided_at}` : ""}
                                    {approval.decision_note ? ` — “${approval.decision_note}”` : ""}
                                  </p>
                                ) : null}

                                {approval.state === "pending" && canApprove ? (
                                  <div className="approval-decision-row">
                                    <label className="sr-only" htmlFor={`note-${approval.id}`}>
                                      Decision note for {approval.id}
                                    </label>
                                    <input
                                      id={`note-${approval.id}`}
                                      type="text"
                                      className="team-select approval-note-input"
                                      placeholder="Optional decision note"
                                      value={decisionNotes[approval.id] ?? ""}
                                      disabled={isBusy}
                                      onChange={(ev) => {
                                        const val = ev.target.value;
                                        setDecisionNotes((prev) => ({ ...prev, [approval.id]: val }));
                                      }}
                                    />
                                    <button
                                      type="button"
                                      className="btn-ink btn-sm"
                                      disabled={isBusy}
                                      onClick={() => void onDecideApproval(c, approval, "approved")}
                                    >
                                      {isBusy ? "Saving…" : "Approve"}
                                    </button>
                                    <button
                                      type="button"
                                      className="btn-ghost btn-sm"
                                      disabled={isBusy}
                                      onClick={() => void onDecideApproval(c, approval, "rejected")}
                                    >
                                      Reject
                                    </button>
                                  </div>
                                ) : null}

                                {approval.state === "approved" && canDispatch ? (
                                  <div className="approval-decision-row">
                                    <button
                                      type="button"
                                      className="btn-ink btn-sm"
                                      disabled={isBusy || !c.enabled}
                                      onClick={() => void onSendApprovedDispatch(c, approval)}
                                    >
                                      {isBusy ? "Sending…" : "Send Approved Dispatch"}
                                    </button>
                                    {!c.enabled ? (
                                      <span className="explain" style={{ marginTop: 0 }}>
                                        Enable this connector before dispatching.
                                      </span>
                                    ) : null}
                                  </div>
                                ) : null}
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
