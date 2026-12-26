"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import type {
  ConnectorView,
  McpInfo,
  McpServerView,
  PluginManifest,
  ReadyResponse,
} from "@/lib/types";

type PollInterval = "30s" | "60s" | "Paused";

type BadgeTone = "pos" | "warn" | "neg" | "quiet";

const POLL_MS: Record<Exclude<PollInterval, "Paused">, number> = {
  "30s": 30_000,
  "60s": 60_000,
};

const IST_TIME_SECONDS = new Intl.DateTimeFormat("en-GB", {
  timeZone: "Asia/Kolkata",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
  hour12: false,
});

const IST_TIME_MINUTES = new Intl.DateTimeFormat("en-GB", {
  timeZone: "Asia/Kolkata",
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});

function parseTimestamp(raw: string | null | undefined): Date | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;
  // Normalize SQLite "YYYY-MM-DD HH:MM:SS" timestamps as UTC if no timezone is present.
  const normalized = /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}/.test(trimmed)
    ? `${trimmed.replace(" ", "T")}Z`
    : trimmed;
  const date = new Date(normalized);
  return Number.isNaN(date.getTime()) ? null : date;
}

function formatTimeWithSecondsIST(iso: string): string {
  const date = parseTimestamp(iso);
  if (!date) return "—";
  return `${IST_TIME_SECONDS.format(date)} IST`;
}

function formatLatestTestIST(timestamps: Array<string | null | undefined>): string | null {
  let latest: Date | null = null;
  for (const raw of timestamps) {
    const parsed = parseTimestamp(raw);
    if (parsed && (!latest || parsed.getTime() > latest.getTime())) {
      latest = parsed;
    }
  }
  if (!latest) return null;
  return `${IST_TIME_MINUTES.format(latest)} IST`;
}

function isReadyResponse(value: unknown): value is ReadyResponse {
  if (!value || typeof value !== "object") return false;
  const v = value as Record<string, unknown>;
  if (!v.checks || typeof v.checks !== "object") return false;
  const checks = v.checks as Record<string, unknown>;
  return typeof checks.database === "string" && typeof checks.ai_service === "string";
}

function jumpToPanel(ev: React.MouseEvent<HTMLAnchorElement>, panelId: string) {
  const target = document.getElementById(panelId);
  if (!target) return;
  ev.preventDefault();
  const reducedMotion =
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  target.scrollIntoView({ behavior: reducedMotion ? "auto" : "smooth", block: "start" });
  target.focus({ preventScroll: true });
  if (typeof window !== "undefined" && window.history?.replaceState) {
    window.history.replaceState(null, "", `#${panelId}`);
  }
}

export default function ServiceHealthGrid({
  initialReady,
  initialCheckedAt,
  connectors,
  mcpServers,
  mcpInfo,
  plugins,
  pluginsReachable,
  skillsCount,
  aiReachable,
  canConnectors,
  canSkills,
}: {
  initialReady: ReadyResponse | null;
  initialCheckedAt: string;
  connectors: ConnectorView[];
  mcpServers: McpServerView[];
  mcpInfo: McpInfo;
  plugins: PluginManifest[];
  pluginsReachable: boolean;
  skillsCount: number;
  aiReachable: boolean;
  canConnectors: boolean;
  canSkills: boolean;
}) {
  const [ready, setReady] = useState<ReadyResponse | null>(initialReady);
  const [lastCheckedAt, setLastCheckedAt] = useState<string>(initialCheckedAt);
  const [interval, setIntervalMode] = useState<PollInterval>("30s");
  const [checking, setChecking] = useState(false);
  const [probeError, setProbeError] = useState<string | null>(null);
  const [liveMessage, setLiveMessage] = useState<string>(() => {
    if (!initialReady) {
      return "Service readiness check pending.";
    }
    const issues: string[] = [];
    if (initialReady.checks.database !== "ok") issues.push("database error");
    if (initialReady.checks.ai_service !== "ok") issues.push("AI service unreachable");
    return issues.length > 0 ? `Degraded service health detected: ${issues.join(", ")}.` : "";
  });

  const initialMode = initialReady?.mode ?? "";
  const abortRef = useRef<AbortController | null>(null);

  const fetchReadyState = useCallback(
    async (announce: boolean, showSpinner: boolean) => {
      abortRef.current?.abort();
      const controller = new AbortController();
      abortRef.current = controller;

      if (showSpinner) {
        setChecking(true);
        setProbeError(null);
      }

      try {
        const res = await fetch("/api/ready", {
          method: "GET",
          credentials: "include",
          cache: "no-store",
          signal: controller.signal,
        });
        const checkedIso = new Date().toISOString();
        const body = await res.json().catch(() => null);

        if (controller.signal.aborted) return;

        if (isReadyResponse(body)) {
          setReady(body);
          setLastCheckedAt(checkedIso);
          setProbeError(null);

          const issues: string[] = [];
          if (body.checks.database !== "ok") issues.push("database error");
          if (body.checks.ai_service !== "ok") issues.push("AI service unreachable");

          if (announce || issues.length > 0) {
            const ts = formatTimeWithSecondsIST(checkedIso);
            if (issues.length > 0) {
              setLiveMessage(
                `Service health checked at ${ts}. Degraded: ${issues.join(", ")}.`,
              );
            } else {
              setLiveMessage(
                `Service health checked at ${ts}. Database ready and AI service ready.`,
              );
            }
          }
        } else {
          setReady({
            status: "degraded",
            checks: { database: "error", ai_service: "unreachable" },
            mode: initialMode,
          });
          setLastCheckedAt(checkedIso);
          setProbeError(`Readiness probe returned HTTP ${res.status}.`);
          setLiveMessage(
            `Service health check failed at ${formatTimeWithSecondsIST(checkedIso)} with HTTP ${res.status}.`,
          );
        }
      } catch (err) {
        if (err instanceof Error && err.name === "AbortError") return;
        const checkedIso = new Date().toISOString();
        setReady({
          status: "degraded",
          checks: { database: "error", ai_service: "unreachable" },
          mode: initialMode,
        });
        setLastCheckedAt(checkedIso);
        setProbeError("Could not reach /api/ready.");
        setLiveMessage(
          `Service health check failed at ${formatTimeWithSecondsIST(checkedIso)}. Readiness endpoint unreachable.`,
        );
      } finally {
        if (showSpinner && !controller.signal.aborted) {
          setChecking(false);
        }
      }
    },
    [initialMode],
  );

  // Query /api/ready on initial browser load so client state reflects live readiness (including 503 bodies).
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void fetchReadyState(false, false);
    }, 0);
    return () => {
      window.clearTimeout(timer);
      abortRef.current?.abort();
    };
  }, [fetchReadyState]);

  // Polling interval timer.
  useEffect(() => {
    if (interval === "Paused") return;
    const ms = POLL_MS[interval];
    const id = window.setInterval(() => {
      void fetchReadyState(false, false);
    }, ms);
    return () => window.clearInterval(id);
  }, [interval, fetchReadyState]);

  // Derive Database card state from /api/ready
  const dbCheck = ready?.checks.database ?? "unknown";
  const dbOk = dbCheck === "ok";
  const dbBadgeText =
    dbCheck === "ok" ? "Ready" : dbCheck === "error" ? "Error" : "Checking";
  const dbTone: BadgeTone =
    dbCheck === "ok" ? "pos" : dbCheck === "error" ? "neg" : "quiet";

  // Derive AI service card state from /api/ready + skills reachability
  const aiCheck = ready?.checks.ai_service ?? (aiReachable ? "ok" : "unreachable");
  const aiOk = aiCheck === "ok";
  const aiBadgeText = aiOk ? "Ready" : "Unreachable";
  const aiTone: BadgeTone = aiOk ? "pos" : "neg";

  // Derive Connectors card state from ConnectorView[]
  const connectorsEnabled = connectors.filter((c) => c.enabled).length;
  const connectorsHealthy = connectors.filter((c) => c.last_test_ok === true).length;
  const connectorsFailed = connectors.filter((c) => c.last_test_ok === false).length;
  const connectorsLastTest = formatLatestTestIST(connectors.map((c) => c.last_tested_at));
  const connectorsTone: BadgeTone =
    connectorsFailed > 0
      ? "neg"
      : connectorsHealthy > 0
        ? "pos"
        : connectors.length === 0
          ? "quiet"
          : "warn";
  const connectorsBadgeText =
    connectorsFailed > 0
      ? `${connectorsFailed} test${connectorsFailed === 1 ? "" : "s"} failed`
      : connectorsHealthy > 0
        ? "Healthy"
        : connectors.length === 0
          ? "None configured"
          : "Not tested";

  // Derive MCP servers card state from McpServerView[] + McpInfo.reachable
  const mcpEnabled = mcpServers.filter((s) => s.enabled).length;
  const mcpFailed = mcpServers.filter((s) => s.last_test_ok === false).length;
  const mcpHealthy = mcpServers.filter((s) => s.last_test_ok === true).length;
  const mcpDiscoveredTools = mcpServers.reduce((acc, s) => acc + s.tools.length, 0);
  const mcpLastTest = formatLatestTestIST(mcpServers.map((s) => s.last_tested_at));
  const mcpBuiltInReachable = Boolean(mcpInfo.reachable);

  let mcpTone: BadgeTone;
  let mcpBadgeText: string;
  if (canConnectors) {
    if (mcpFailed > 0) {
      mcpTone = "neg";
      mcpBadgeText = `${mcpFailed} test${mcpFailed === 1 ? "" : "s"} failed`;
    } else if (mcpHealthy > 0 || (mcpServers.length === 0 && canSkills && mcpBuiltInReachable)) {
      mcpTone = "pos";
      mcpBadgeText = "Healthy";
    } else if (mcpServers.length === 0) {
      mcpTone = canSkills && !mcpBuiltInReachable ? "neg" : "quiet";
      mcpBadgeText = canSkills && !mcpBuiltInReachable ? "Offline" : "None registered";
    } else {
      mcpTone = "warn";
      mcpBadgeText = "Not tested";
    }
  } else {
    mcpTone = mcpBuiltInReachable ? "pos" : "neg";
    mcpBadgeText = mcpBuiltInReachable ? "Reachable" : "Offline";
  }

  // Derive Plugins card state from pluginsReachable + PluginManifest[]
  const pluginsEnabled = plugins.filter((p) => p.enabled).length;
  const pluginsDisabled = plugins.length - pluginsEnabled;
  const pluginsRequireApproval = plugins.some((p) => p.requires_human_approval);
  const pluginsTone: BadgeTone = pluginsReachable ? "pos" : "neg";
  const pluginsBadgeText = pluginsReachable ? "Reachable" : "Offline";

  // Count degraded issues strictly from visible cards
  let issueCount = 0;
  if (dbCheck === "error") issueCount += 1;
  if (!aiOk) issueCount += 1;
  if (canConnectors && connectorsFailed > 0) issueCount += 1;
  if (canConnectors && mcpFailed > 0) issueCount += 1;
  if (canSkills && !mcpBuiltInReachable) issueCount += 1;
  if ((canConnectors || canSkills) && !pluginsReachable) issueCount += 1;

  const overallTone: BadgeTone = issueCount > 0 ? "neg" : dbOk && aiOk ? "pos" : "quiet";
  const overallLabel =
    issueCount > 0
      ? `Degraded · ${issueCount} issue${issueCount === 1 ? "" : "s"}`
      : dbOk && aiOk
        ? "All ready"
        : "Checking";

  const showConnectorsCard = canConnectors;
  const showMcpCard = canConnectors || canSkills;
  const showPluginsCard = canConnectors || canSkills;
  const secondaryCardCount =
    Number(showConnectorsCard) + Number(showMcpCard) + Number(showPluginsCard);

  return (
    <section className="health-section" aria-labelledby="service-health-heading">
      <div className="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {liveMessage}
      </div>

      <div className="health-toolbar">
        <div className="health-toolbar-left">
          <h2 id="service-health-heading" className="health-heading">
            Service health
          </h2>
          <span className="health-badge" data-tone={overallTone}>
            {overallLabel}
          </span>
          <span className="health-timestamp mono">
            Last checked {formatTimeWithSecondsIST(lastCheckedAt)}
          </span>
        </div>

        <div className="health-toolbar-right">
          <div
            className="health-interval-group"
            role="group"
            aria-label="Polling interval"
          >
            {(["30s", "60s", "Paused"] as const).map((opt) => (
              <button
                key={opt}
                type="button"
                className="health-interval-btn"
                aria-pressed={interval === opt}
                onClick={() => setIntervalMode(opt)}
              >
                {opt}
              </button>
            ))}
          </div>

          <span className="health-sse-stub mono">
            Live feed: Polling fallback (SSE stub)
          </span>

          <button
            type="button"
            className="health-recheck-btn"
            disabled={checking}
            aria-busy={checking}
            onClick={() => void fetchReadyState(true, true)}
          >
            <svg
              className={checking ? "health-refresh-icon is-spinning" : "health-refresh-icon"}
              width="14"
              height="14"
              viewBox="0 0 16 16"
              fill="none"
              aria-hidden="true"
            >
              <path
                d="M13.5 8a5.5 5.5 0 1 1-1.35-3.61M13.5 2.5v2.75h-2.75"
                stroke="currentColor"
                strokeWidth="1.5"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
            <span>{checking ? "Rechecking…" : "Recheck now"}</span>
          </button>
        </div>
      </div>

      {probeError ? (
        <p className="health-probe-error" role="alert">
          {probeError}
        </p>
      ) : null}

      {/* Top row: Core platform readiness (Database & AI service) */}
      <div className="health-grid-core">
        <article className="health-card" data-degraded={dbCheck === "error" ? "true" : "false"}>
          <div className="health-card-core-row">
            <div className="health-card-body">
              <div className="health-card-title-row">
                <h3 className="health-card-title">Database</h3>
                <span className="health-badge" data-tone={dbTone}>
                  {dbBadgeText}
                </span>
              </div>
              <p className="health-card-desc">
                {dbOk ? (
                  <>
                    SQLite connection verified via <code className="mono">/api/ready</code>
                  </>
                ) : dbCheck === "error" ? (
                  <>
                    Database readiness check failed via <code className="mono">/api/ready</code>
                  </>
                ) : (
                  <>
                    Checking SQLite readiness via <code className="mono">/api/ready</code>
                  </>
                )}
              </p>
            </div>
            {ready?.mode ? (
              <span className="health-mode-pill mono">{ready.mode}</span>
            ) : null}
          </div>
        </article>

        <article className="health-card" data-degraded={!aiOk ? "true" : "false"}>
          <div className="health-card-core-row">
            <div className="health-card-body">
              <div className="health-card-title-row">
                <h3 className="health-card-title">AI service</h3>
                <span className="health-badge" data-tone={aiTone}>
                  {aiBadgeText}
                </span>
              </div>
              <p className="health-card-desc">
                {aiOk
                  ? canSkills
                    ? `Readiness probe passed · ${skillsCount} AI skill${skillsCount === 1 ? "" : "s"} ${aiReachable ? "online" : "loaded"}`
                    : "Readiness probe passed via /api/ready"
                  : "Readiness probe failed · AI skills offline"}
              </p>
            </div>
            {canSkills ? (
              <a
                href="#skills"
                className="health-jump-link"
                onClick={(ev) => jumpToPanel(ev, "skills")}
              >
                Inspect AI skills <span aria-hidden="true">→</span>
              </a>
            ) : null}
          </div>
        </article>
      </div>

      {/* Bottom row: Connectors, MCP servers, Plugins (RBAC-filtered) */}
      {secondaryCardCount > 0 ? (
        <div
          className="health-grid-integrations"
          data-cols={secondaryCardCount}
        >
          {showConnectorsCard ? (
            <article
              className="health-card"
              data-degraded={connectorsFailed > 0 ? "true" : "false"}
            >
              <div className="health-card-body">
                <div className="health-card-head">
                  <h3 className="health-card-title">Connectors</h3>
                  <span className="health-badge" data-tone={connectorsTone}>
                    {connectorsBadgeText}
                  </span>
                </div>
                <p className="health-card-metrics mono">
                  {connectors.length === 0
                    ? "0 configured"
                    : `${connectorsEnabled} enabled · ${connectorsHealthy} healthy · ${connectorsFailed} failed`}
                </p>
              </div>
              <div className="health-card-foot">
                <span className="health-card-meta mono">
                  {connectorsLastTest ? `Last test ${connectorsLastTest}` : "No tests recorded"}
                </span>
                <a
                  href="#connectors"
                  className="health-jump-link"
                  onClick={(ev) => jumpToPanel(ev, "connectors")}
                >
                  Jump to connectors <span aria-hidden="true">→</span>
                </a>
              </div>
            </article>
          ) : null}

          {showMcpCard ? (
            <article
              className="health-card"
              data-degraded={
                (canConnectors && mcpFailed > 0) || (canSkills && !mcpBuiltInReachable)
                  ? "true"
                  : "false"
              }
            >
              <div className="health-card-body">
                <div className="health-card-head">
                  <h3 className="health-card-title">
                    {canConnectors ? "MCP servers" : "MCP server"}
                  </h3>
                  <span className="health-badge" data-tone={mcpTone}>
                    {mcpBadgeText}
                  </span>
                </div>
                <p className="health-card-metrics mono">
                  {canConnectors
                    ? `${mcpEnabled} enabled · ${mcpDiscoveredTools} tool${mcpDiscoveredTools === 1 ? "" : "s"} discovered`
                    : `${mcpInfo.tools_count} tool${mcpInfo.tools_count === 1 ? "" : "s"} · ${mcpInfo.resources_count} resource${mcpInfo.resources_count === 1 ? "" : "s"}`}
                </p>
                {canConnectors && canSkills ? (
                  <p className="health-card-sub">
                    Built-in MCP {mcpBuiltInReachable ? "online" : "offline"} ·{" "}
                    <a
                      href="#mcp-server"
                      className="health-jump-link-inline"
                      onClick={(ev) => jumpToPanel(ev, "mcp-server")}
                    >
                      Inspect MCP server
                    </a>
                  </p>
                ) : null}
              </div>
              <div className="health-card-foot">
                <span className="health-card-meta mono">
                  {canConnectors
                    ? mcpLastTest
                      ? `Last test ${mcpLastTest}`
                      : "No tests recorded"
                    : mcpBuiltInReachable
                      ? `${mcpInfo.name} online`
                      : `${mcpInfo.name} offline`}
                </span>
                {canConnectors ? (
                  <a
                    href="#mcp-servers"
                    className="health-jump-link"
                    onClick={(ev) => jumpToPanel(ev, "mcp-servers")}
                  >
                    Jump to MCP servers <span aria-hidden="true">→</span>
                  </a>
                ) : (
                  <a
                    href="#mcp-server"
                    className="health-jump-link"
                    onClick={(ev) => jumpToPanel(ev, "mcp-server")}
                  >
                    Inspect MCP server <span aria-hidden="true">→</span>
                  </a>
                )}
              </div>
            </article>
          ) : null}

          {showPluginsCard ? (
            <article
              className="health-card"
              data-degraded={!pluginsReachable ? "true" : "false"}
            >
              <div className="health-card-body">
                <div className="health-card-head">
                  <h3 className="health-card-title">Plugins</h3>
                  <span className="health-badge" data-tone={pluginsTone}>
                    {pluginsBadgeText}
                  </span>
                </div>
                <p className="health-card-metrics mono">
                  {`${pluginsEnabled} enabled · ${pluginsDisabled} disabled`}
                </p>
              </div>
              <div className="health-card-foot">
                <span className="health-card-meta">
                  {pluginsRequireApproval ? "Approval policy active" : "No approval gates"}
                </span>
                <a
                  href="#plugins"
                  className="health-jump-link"
                  onClick={(ev) => jumpToPanel(ev, "plugins")}
                >
                  Jump to plugins <span aria-hidden="true">→</span>
                </a>
              </div>
            </article>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
