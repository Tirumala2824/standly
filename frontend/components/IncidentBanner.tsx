"use client";

import Link from "next/link";
import { useEffect, useSyncExternalStore } from "react";

export type IncidentSeverity = "critical" | "warning";

export type IncidentItem = {
  id: string;
  summary: string;
  href: string;
  actionLabel: string;
  count: number;
  severity?: IncidentSeverity;
};

export type IncidentBannerProps = {
  routeKey: string;
  items: IncidentItem[];
  dismissible?: boolean;
};

const STORAGE_PREFIX = "standly:incident-dismissed:";
const DISMISS_EVENT = "standly:incident-dismiss-change";

function readDismissedCount(storageKey: string): number | null {
  try {
    const raw = window.sessionStorage.getItem(storageKey);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { count?: unknown };
    return typeof parsed.count === "number" && Number.isFinite(parsed.count) ? parsed.count : null;
  } catch {
    return null;
  }
}

function writeDismissedCount(storageKey: string, count: number): void {
  try {
    window.sessionStorage.setItem(storageKey, JSON.stringify({ count }));
    window.dispatchEvent(new Event(DISMISS_EVENT));
  } catch {
    // Ignore storage quota or privacy-mode errors.
  }
}

function clearDismissedCount(storageKey: string): void {
  try {
    window.sessionStorage.removeItem(storageKey);
    window.dispatchEvent(new Event(DISMISS_EVENT));
  } catch {
    // Ignore storage errors.
  }
}

function subscribeDismissStore(callback: () => void): () => void {
  if (typeof window === "undefined") return () => {};
  window.addEventListener(DISMISS_EVENT, callback);
  window.addEventListener("storage", callback);
  return () => {
    window.removeEventListener(DISMISS_EVENT, callback);
    window.removeEventListener("storage", callback);
  };
}

function focusAnchorTarget(href: string): void {
  if (typeof window === "undefined" || !href.startsWith("#")) return;
  const targetId = href.slice(1);
  if (!targetId) return;
  const target = document.getElementById(targetId);
  if (!target) return;

  const prefersReducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  target.scrollIntoView({ behavior: prefersReducedMotion ? "auto" : "smooth", block: "start" });

  if (!target.hasAttribute("tabindex")) {
    target.setAttribute("tabindex", "-1");
  }
  target.focus({ preventScroll: true });

  if (window.location.hash !== href) {
    window.history.replaceState(null, "", href);
  }
}

/**
 * Route-scoped sticky incident banner pinned directly below `.topbar`.
 * Populated strictly from already-fetched page data; renders null when zero active incidents exist.
 */
export default function IncidentBanner({
  routeKey,
  items,
  dismissible = true,
}: IncidentBannerProps) {
  const activeItems = items.filter((item) => item.count > 0);
  const totalCount = activeItems.reduce((sum, item) => sum + item.count, 0);
  const severity: IncidentSeverity = activeItems.some(
    (item) => (item.severity ?? "critical") === "critical",
  )
    ? "critical"
    : "warning";

  const storageKey = `${STORAGE_PREFIX}${routeKey}`;
  const dismissedAtCount = useSyncExternalStore(
    subscribeDismissStore,
    () => readDismissedCount(storageKey),
    () => null,
  );

  useEffect(() => {
    if (dismissedAtCount !== null && (totalCount > dismissedAtCount || totalCount === 0)) {
      clearDismissedCount(storageKey);
    }
  }, [storageKey, dismissedAtCount, totalCount]);

  if (activeItems.length === 0 || totalCount <= 0) {
    return null;
  }

  const isDismissed = dismissedAtCount !== null && totalCount <= dismissedAtCount;
  if (isDismissed) {
    return null;
  }

  const uniqueActions: IncidentItem[] = [];
  const seenHrefs = new Set<string>();
  for (const item of activeItems) {
    if (!seenHrefs.has(item.href)) {
      seenHrefs.add(item.href);
      uniqueActions.push(item);
    }
  }

  function handleDismiss() {
    writeDismissedCount(storageKey, totalCount);
  }

  const isCritical = severity === "critical";

  return (
    <div className="incident-banner-sticky no-print" data-incident-route={routeKey}>
      <div
        className="incident-banner"
        data-severity={severity}
        role={isCritical ? "alert" : "status"}
        aria-live={isCritical ? "assertive" : "polite"}
        aria-atomic="true"
      >
        <div className="incident-banner-left">
          <span className="incident-banner-badge">
            {isCritical ? "URGENT" : "ATTENTION"}
          </span>
          <p className="incident-banner-summary">
            {activeItems.map((item, idx) => (
              <span key={item.id}>
                {idx > 0 ? <span className="incident-banner-sep" aria-hidden="true"> · </span> : null}
                {item.summary}
              </span>
            ))}
          </p>
        </div>

        <div className="incident-banner-actions">
          {uniqueActions.map((item) =>
            item.href.startsWith("#") ? (
              <a
                key={item.id}
                href={item.href}
                className="incident-banner-link"
                onClick={(event) => {
                  event.preventDefault();
                  focusAnchorTarget(item.href);
                }}
              >
                {item.actionLabel}
              </a>
            ) : (
              <Link key={item.id} href={item.href} className="incident-banner-link">
                {item.actionLabel}
              </Link>
            ),
          )}
          {dismissible ? (
            <button
              type="button"
              className="incident-banner-dismiss"
              onClick={handleDismiss}
              aria-label="Dismiss incident banner for this session"
            >
              Dismiss
            </button>
          ) : null}
        </div>
      </div>
    </div>
  );
}
