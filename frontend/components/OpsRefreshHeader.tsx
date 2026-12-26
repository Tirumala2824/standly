"use client";

import { useRouter } from "next/navigation";
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { createOpsFeedStub, type OpsFeedRoute } from "@/lib/opsFeedStub";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

export type RefreshIntervalKey = "off" | "15s" | "30s" | "60s";

const INTERVAL_OPTIONS: ReadonlyArray<{ key: RefreshIntervalKey; label: string; ms: number | null }> = [
  { key: "off", label: "Off", ms: null },
  { key: "15s", label: "15s", ms: 15_000 },
  { key: "30s", label: "30s", ms: 30_000 },
  { key: "60s", label: "60s", ms: 60_000 },
];

const INTERVAL_MS: Record<RefreshIntervalKey, number | null> = {
  off: null,
  "15s": 15_000,
  "30s": 30_000,
  "60s": 60_000,
};

const STORAGE_KEY = "standly:ops-refresh-interval";
const HEALTH_TIMEOUT_MS = 10_000;

function isRefreshIntervalKey(value: string | null): value is RefreshIntervalKey {
  return value === "off" || value === "15s" || value === "30s" || value === "60s";
}

// Module-level store for sessionStorage-persisted interval preference (hydration-safe).
const intervalListeners = new Set<() => void>();

function readStoredInterval(): RefreshIntervalKey {
  try {
    const saved = window.sessionStorage.getItem(STORAGE_KEY);
    return isRefreshIntervalKey(saved) ? saved : "off";
  } catch {
    return "off";
  }
}

function writeStoredInterval(next: RefreshIntervalKey): void {
  try {
    window.sessionStorage.setItem(STORAGE_KEY, next);
  } catch {
    // Ignore storage access errors in restricted browsing contexts.
  }
  intervalListeners.forEach((listener) => listener());
}

function subscribeInterval(listener: () => void): () => void {
  intervalListeners.add(listener);
  return () => {
    intervalListeners.delete(listener);
  };
}

function getServerInterval(): RefreshIntervalKey {
  return "off";
}

function subscribeVisibility(listener: () => void): () => void {
  document.addEventListener("visibilitychange", listener);
  return () => {
    document.removeEventListener("visibilitychange", listener);
  };
}

function getVisibilitySnapshot(): boolean {
  return document.hidden;
}

function getServerVisibility(): boolean {
  return false;
}

function formatClock(iso: string): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return "--:--:--";
  return parsed.toLocaleTimeString("en-GB", {
    hour12: false,
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    timeZone: "Asia/Kolkata",
  });
}

export type OpsRefreshHeaderProps = {
  initialUpdatedAt: string;
  route: OpsFeedRoute;
};

export default function OpsRefreshHeader({ initialUpdatedAt, route }: OpsRefreshHeaderProps) {
  const router = useRouter();
  const intervalKey = useSyncExternalStore(subscribeInterval, readStoredInterval, getServerInterval);
  const isTabHidden = useSyncExternalStore(subscribeVisibility, getVisibilitySnapshot, getServerVisibility);

  const [isPaused, setIsPaused] = useState(false);
  const [isRefreshing, setIsRefreshing] = useState(false);
  const [hasError, setHasError] = useState(false);
  const [clientUpdatedAt, setClientUpdatedAt] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<StatusMessageValue | null>(null);

  const inFlightRef = useRef(false);
  const mountedRef = useRef(true);
  const abortRef = useRef<AbortController | null>(null);

  const lastUpdatedAt =
    clientUpdatedAt && clientUpdatedAt > initialUpdatedAt ? clientUpdatedAt : initialUpdatedAt;

  // Connect the typed SSE feed stub for this route and clean up on unmount.
  useEffect(() => {
    mountedRef.current = true;
    const feed = createOpsFeedStub({ route });
    feed.connect();
    const unsubscribe = feed.subscribe(() => {
      // Stub adapter emits no events; future SSE events will trigger refresh here.
    });
    return () => {
      mountedRef.current = false;
      abortRef.current?.abort();
      unsubscribe();
      feed.disconnect();
    };
  }, [route]);

  const performRefresh = useCallback(
    async (trigger: "manual" | "interval") => {
      if (inFlightRef.current) return;
      inFlightRef.current = true;
      setIsRefreshing(true);

      const controller = new AbortController();
      abortRef.current = controller;
      const timeoutId = window.setTimeout(() => controller.abort(), HEALTH_TIMEOUT_MS);

      try {
        const res = await fetch("/api/health", {
          method: "GET",
          credentials: "include",
          cache: "no-store",
          signal: controller.signal,
        });

        if (!mountedRef.current) return;

        if (!res.ok) {
          setHasError(true);
          setStatusMsg({
            kind: "err",
            text: `Refresh failed: health check returned ${res.status}. Showing last loaded data.`,
          });
          return;
        }

        const nowIso = new Date().toISOString();
        setHasError(false);
        setClientUpdatedAt(nowIso);
        router.refresh();

        if (trigger === "manual") {
          setStatusMsg({
            kind: "ok",
            text: `Refreshed at ${formatClock(nowIso)}`,
          });
        } else {
          // Keep routine background ticks silent; only clear a previous error banner.
          setStatusMsg((prev) => (prev?.kind === "err" ? null : prev));
        }
      } catch (err) {
        if (!mountedRef.current) return;
        const isAbort = err instanceof Error && err.name === "AbortError";
        setHasError(true);
        setStatusMsg({
          kind: "err",
          text: isAbort
            ? "Refresh timed out checking /api/health. Showing last loaded data."
            : "Could not reach /api/health. Showing last loaded data.",
        });
      } finally {
        window.clearTimeout(timeoutId);
        if (abortRef.current === controller) {
          abortRef.current = null;
        }
        inFlightRef.current = false;
        if (mountedRef.current) {
          setIsRefreshing(false);
        }
      }
    },
    [router],
  );

  // Manage scheduled polling timer based on interval, manual pause, and tab visibility.
  useEffect(() => {
    const ms = INTERVAL_MS[intervalKey];
    if (!ms || isPaused || isTabHidden) return;

    const timerId = window.setInterval(() => {
      if (!document.hidden) {
        void performRefresh("interval");
      }
    }, ms);

    return () => {
      window.clearInterval(timerId);
    };
  }, [intervalKey, isPaused, isTabHidden, performRefresh]);

  const handleIntervalSelect = (next: RefreshIntervalKey) => {
    writeStoredInterval(next);
    if (isPaused) {
      setIsPaused(false);
    }
  };

  const handleTogglePause = () => {
    setIsPaused((prev) => {
      const next = !prev;
      setStatusMsg({
        kind: "info",
        text: next ? "Auto-refresh paused" : "Auto-refresh resumed",
      });
      return next;
    });
  };

  const badgeState: "error" | "paused" | "polling" | "manual" = hasError
    ? "error"
    : isPaused
      ? "paused"
      : intervalKey !== "off" && isTabHidden
        ? "paused"
        : intervalKey !== "off"
          ? "polling"
          : "manual";

  const badgeLabel = hasError
    ? "Feed stub · offline"
    : isPaused
      ? "Feed stub · paused"
      : intervalKey !== "off" && isTabHidden
        ? "Feed stub · tab paused"
        : intervalKey !== "off"
          ? "Feed stub · polling"
          : "Feed stub · manual";

  return (
    <section
      className="ops-refresh-bar no-print"
      aria-label="Operations refresh controls"
      data-feed-mode="stub"
      data-feed-state={badgeState}
      data-ops-route={route}
    >
      <div className="ops-refresh-row">
        <div className="ops-refresh-left">
          <span className="ops-feed-badge" data-state={badgeState}>
            <span className="ops-feed-dot" data-state={badgeState} aria-hidden="true" />
            <span>{badgeLabel}</span>
          </span>
          <time className="ops-refresh-time mono" dateTime={lastUpdatedAt}>
            Updated {formatClock(lastUpdatedAt)}
          </time>
        </div>

        <div className="ops-refresh-controls">
          <div className="ops-interval-group" role="group" aria-label="Auto-refresh interval">
            {INTERVAL_OPTIONS.map((opt) => {
              const active = intervalKey === opt.key;
              return (
                <button
                  key={opt.key}
                  type="button"
                  className={`ops-interval-btn${active ? " active" : ""}`}
                  aria-pressed={active}
                  onClick={() => handleIntervalSelect(opt.key)}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>

          <button
            type="button"
            className="ops-pause-btn"
            aria-pressed={isPaused}
            onClick={handleTogglePause}
          >
            {isPaused ? "Resume" : "Pause"}
          </button>

          <button
            type="button"
            className="btn-ink btn-sm"
            disabled={isRefreshing}
            aria-busy={isRefreshing}
            onClick={() => {
              void performRefresh("manual");
            }}
          >
            {isRefreshing ? "Refreshing…" : "Refresh now"}
          </button>
        </div>
      </div>

      <StatusMessage message={statusMsg} className="ops-refresh-status" />
    </section>
  );
}
