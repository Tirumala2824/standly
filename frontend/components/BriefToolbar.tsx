"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useEffect, useId, useState } from "react";
import { clientGetJSON, clientGetText, errorText, postJSON } from "@/lib/api";
import type {
  ConnectorApprovalView,
  ConnectorDispatchResponse,
  ConnectorView,
} from "@/lib/types";
import { Tag } from "./Tags";

type SlackOption = {
  id: string;
  name: string;
  channel: string | null;
  requireApproval: boolean;
};

type Props = {
  date: string;
  team: string;
  teams: string[];
  canDispatch: boolean;
};

function buildBriefQuery(date: string, team: string): string {
  const params = new URLSearchParams();
  params.set("date", date);
  if (team.trim()) params.set("team", team.trim());
  return params.toString();
}

async function copyTextToClipboard(text: string): Promise<void> {
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text);
    return;
  }
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.setAttribute("readonly", "");
  textarea.style.position = "fixed";
  textarea.style.opacity = "0";
  document.body.appendChild(textarea);
  textarea.select();
  const ok = document.execCommand("copy");
  document.body.removeChild(textarea);
  if (!ok) {
    throw new Error("Clipboard write failed");
  }
}

export default function BriefToolbar({ date, team, teams, canDispatch }: Props) {
  const router = useRouter();
  const dateInputId = useId();
  const teamSelectId = useId();
  const connectorSelectId = useId();

  const [copyBusy, setCopyBusy] = useState(false);
  const [copyStatus, setCopyStatus] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  const [slackOpen, setSlackOpen] = useState(false);
  const [slackLoading, setSlackLoading] = useState(false);
  const [slackSubmitting, setSlackSubmitting] = useState(false);
  const [slackConnectors, setSlackConnectors] = useState<SlackOption[]>([]);
  const [selectedConnectorId, setSelectedConnectorId] = useState("");
  const [previewMarkdown, setPreviewMarkdown] = useState("");
  const [slackError, setSlackError] = useState<string | null>(null);
  const [slackResult, setSlackResult] = useState<{
    kind: "approval" | "dispatched";
    text: string;
  } | null>(null);

  const query = buildBriefQuery(date, team);
  const markdownPath = `/api/reports/daily.md?${query}`;
  const teamOptions = team && !teams.includes(team) ? [team, ...teams] : teams;

  useEffect(() => {
    if (!slackOpen) return;
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") setSlackOpen(false);
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [slackOpen]);

  function navigateWith(nextDate: string, nextTeam: string) {
    const safeDate = nextDate || date;
    router.push(`/brief?${buildBriefQuery(safeDate, nextTeam)}`);
  }

  async function onCopyMarkdown() {
    setCopyBusy(true);
    setCopyStatus(null);
    try {
      const res = await clientGetText(markdownPath);
      if (!res.ok) {
        setCopyStatus({ kind: "err", text: res.detail ?? "Could not fetch Markdown brief." });
        return;
      }
      await copyTextToClipboard(res.text);
      setCopyStatus({ kind: "ok", text: "Copied Markdown brief to clipboard." });
    } catch {
      setCopyStatus({ kind: "err", text: "Could not copy to clipboard. Try Download Markdown instead." });
    } finally {
      setCopyBusy(false);
    }
  }

  function onPrint() {
    if (typeof window !== "undefined") {
      window.print();
    }
  }

  async function onToggleSlack() {
    if (slackOpen) {
      setSlackOpen(false);
      return;
    }
    setSlackOpen(true);
    setSlackLoading(true);
    setSlackError(null);
    setSlackResult(null);
    try {
      const [connRes, mdRes] = await Promise.all([
        clientGetJSON<{ connectors: ConnectorView[] }>("/api/connectors"),
        clientGetText(markdownPath),
      ]);
      if (!connRes.ok) {
        setSlackError(errorText(connRes.data, "Could not load Slack connectors."));
        return;
      }
      if (!mdRes.ok) {
        setSlackError(mdRes.detail ?? "Could not load Daily Brief Markdown preview.");
        return;
      }
      const list = "connectors" in connRes.data ? connRes.data.connectors : [];
      const enabledSlack: SlackOption[] = list
        .filter((c) => c.kind === "slack" && c.enabled)
        .map((c) => ({
          id: c.id,
          name: c.name,
          channel: typeof c.config?.channel === "string" && c.config.channel.trim() ? c.config.channel.trim() : null,
          requireApproval: c.require_approval !== false,
        }));
      setSlackConnectors(enabledSlack);
      setSelectedConnectorId((prev) =>
        enabledSlack.some((c) => c.id === prev) ? prev : (enabledSlack[0]?.id ?? ""),
      );
      setPreviewMarkdown(mdRes.text);
    } finally {
      setSlackLoading(false);
    }
  }

  const activeConnector = slackConnectors.find((c) => c.id === selectedConnectorId) ?? slackConnectors[0] ?? null;

  async function onSubmitSlack() {
    if (!activeConnector || !previewMarkdown.trim()) return;
    setSlackSubmitting(true);
    setSlackError(null);
    setSlackResult(null);
    try {
      if (activeConnector.requireApproval) {
        const res = await postJSON<{ approval: ConnectorApprovalView }>(
          `/api/connectors/${encodeURIComponent(activeConnector.id)}/approvals`,
          {
            event: "daily_brief",
            payload: { text: previewMarkdown },
          },
        );
        if (!res.ok) {
          setSlackError(errorText(res.data, "Could not submit Slack approval request."));
          return;
        }
        const approvalId = "approval" in res.data ? res.data.approval.id : "";
        setSlackResult({
          kind: "approval",
          text: `Approval request ${approvalId ? `(${approvalId}) ` : ""}submitted for ${activeConnector.name}.`,
        });
      } else {
        const res = await postJSON<ConnectorDispatchResponse>(
          `/api/connectors/${encodeURIComponent(activeConnector.id)}/dispatch`,
          {
            event: "daily_brief",
            payload: { text: previewMarkdown },
          },
        );
        if (!res.ok) {
          setSlackError(errorText(res.data, "Could not send Daily Brief to Slack."));
          return;
        }
        const result = "result" in res.data ? res.data.result : null;
        if (!result?.delivered) {
          setSlackError(result?.message || "Slack dispatch did not complete.");
          return;
        }
        setSlackResult({
          kind: "dispatched",
          text: `Sent to ${activeConnector.name}: ${result.message}`,
        });
      }
    } finally {
      setSlackSubmitting(false);
    }
  }

  return (
    <div className="brief-toolbar-wrap no-print">
      <div className="brief-toolbar-row">
        <div className="brief-filter-group">
          <label className="sr-only" htmlFor={dateInputId}>
            Brief date
          </label>
          <input
            id={dateInputId}
            type="date"
            className="team-select brief-date-input"
            value={date}
            aria-label="Brief date"
            onChange={(ev) => navigateWith(ev.target.value, team)}
          />
          <label className="sr-only" htmlFor={teamSelectId}>
            Team filter
          </label>
          <select
            id={teamSelectId}
            className="team-select"
            value={team}
            aria-label="Team filter"
            onChange={(ev) => navigateWith(date, ev.target.value)}
          >
            <option value="">All teams</option>
            {teamOptions.map((t) => (
              <option key={t} value={t}>
                {t}
              </option>
            ))}
          </select>
        </div>

        <div className="brief-action-group">
          <button
            type="button"
            className="btn-ghost btn-sm"
            disabled={copyBusy}
            onClick={() => void onCopyMarkdown()}
          >
            {copyBusy ? "Copying…" : "Copy Markdown"}
          </button>
          <button type="button" className="btn-ghost btn-sm" onClick={onPrint}>
            Print
          </button>
          <a
            className="btn-ghost btn-sm"
            href={markdownPath}
            download={`standly-brief-${date}.md`}
          >
            Download Markdown
          </a>
          {canDispatch ? (
            <button
              type="button"
              className="btn-ink btn-sm"
              aria-expanded={slackOpen}
              aria-controls="brief-slack-popover"
              onClick={() => void onToggleSlack()}
            >
              Send to Slack
            </button>
          ) : null}
        </div>
      </div>

      {copyStatus ? (
        <div
          role="status"
          aria-live="polite"
          className={copyStatus.kind === "err" ? "callout-warn brief-status" : "callout-dashed brief-status"}
        >
          {copyStatus.text}
        </div>
      ) : null}

      {canDispatch && slackOpen ? (
        <section
          id="brief-slack-popover"
          className="brief-slack-panel no-print"
          aria-label="Send Daily Brief to Slack"
        >
          <div className="panel-head" style={{ marginBottom: 10 }}>
            <h2>Send Daily Brief to Slack</h2>
            <button
              type="button"
              className="btn-ghost btn-sm"
              onClick={() => setSlackOpen(false)}
            >
              Close
            </button>
          </div>

          {slackLoading ? (
            <p className="panel-note" style={{ marginBottom: 0 }}>
              Loading Slack connectors and Markdown preview…
            </p>
          ) : slackError ? (
            <div className="callout-warn" role="alert">
              {slackError}
            </div>
          ) : slackConnectors.length === 0 ? (
            <div className="callout-dashed">
              No enabled Slack connector is configured for your scope.{" "}
              <Link href="/integrations">Configure a Slack connector on Integrations</Link>.
            </div>
          ) : (
            <div className="stack-md">
              <div className="brief-slack-meta">
                <label className="field-label" htmlFor={connectorSelectId}>
                  Slack connector
                  <select
                    id={connectorSelectId}
                    className="team-select"
                    value={activeConnector?.id ?? ""}
                    onChange={(ev) => {
                      setSelectedConnectorId(ev.target.value);
                      setSlackResult(null);
                      setSlackError(null);
                    }}
                  >
                    {slackConnectors.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.name}
                        {c.channel ? ` (${c.channel})` : ""}
                      </option>
                    ))}
                  </select>
                </label>
                {activeConnector ? (
                  <div className="brief-slack-tags">
                    {activeConnector.requireApproval ? (
                      <Tag tone="warn">Requires approval</Tag>
                    ) : (
                      <Tag tone="pos">Direct dispatch</Tag>
                    )}
                    <span className="explain" style={{ marginTop: 0 }}>
                      Work content only · human-triggered delivery
                    </span>
                  </div>
                ) : null}
              </div>

              <div>
                <span className="field-label" style={{ marginBottom: 6 }}>
                  Markdown preview ({date}{team ? ` · ${team}` : ""})
                </span>
                <pre className="brief-preview">{previewMarkdown}</pre>
              </div>

              {slackResult ? (
                <div className="callout-dashed" role="status" aria-live="polite">
                  {slackResult.text}{" "}
                  {slackResult.kind === "approval" ? (
                    <Link href="/integrations">Open Integrations approval queue →</Link>
                  ) : null}
                </div>
              ) : null}

              <div className="brief-slack-actions">
                <button
                  type="button"
                  className="btn-ink btn-sm"
                  disabled={slackSubmitting || !activeConnector}
                  onClick={() => void onSubmitSlack()}
                >
                  {slackSubmitting
                    ? "Submitting…"
                    : activeConnector?.requireApproval
                      ? "Request Slack approval"
                      : "Send to Slack now"}
                </button>
                <button
                  type="button"
                  className="btn-ghost btn-sm"
                  disabled={slackSubmitting}
                  onClick={() => setSlackOpen(false)}
                >
                  Cancel
                </button>
              </div>
            </div>
          )}
        </section>
      ) : null}
    </div>
  );
}
