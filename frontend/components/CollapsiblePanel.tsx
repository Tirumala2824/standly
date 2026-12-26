"use client";

import { useCallback, useId, useSyncExternalStore, type ReactNode } from "react";
import { usePathname } from "next/navigation";

const STORAGE_PREFIX = "standly:panel:";
const PANEL_STORAGE_EVENT = "standly:panel-storage";

function subscribePanelStorage(storageKey: string, onStoreChange: () => void) {
  const onStorage = (e: StorageEvent) => {
    if (e.key === null || e.key === storageKey) {
      onStoreChange();
    }
  };
  const onCustom = (e: Event) => {
    const detail = (e as CustomEvent<string>).detail;
    if (!detail || detail === storageKey) {
      onStoreChange();
    }
  };
  window.addEventListener("storage", onStorage);
  window.addEventListener(PANEL_STORAGE_EVENT, onCustom);
  return () => {
    window.removeEventListener("storage", onStorage);
    window.removeEventListener(PANEL_STORAGE_EVENT, onCustom);
  };
}

function readExpandedSnapshot(storageKey: string): boolean {
  try {
    return window.localStorage.getItem(storageKey) !== "collapsed";
  } catch {
    return true;
  }
}

function getServerSnapshot(): boolean {
  return true;
}

export type CollapsiblePanelProps = {
  /** Stable identifier for this panel within its route. */
  panelId: string;
  /** Optional normalized route key (e.g. "/calls/[id]"). Defaults to current pathname. */
  routeKey?: string;
  /** Visible panel heading rendered inside <h2>. */
  title: string;
  /** Optional id for the <h2> element (for aria-labelledby references). */
  headingId?: string;
  /** Optional count, status tag, or source badge kept visible when collapsed. */
  badge?: ReactNode;
  /** Optional secondary header link/action kept visible in the header bar. */
  headerAction?: ReactNode;
  /** Optional extra classes on the outer <section> (e.g. "panel-muted"). */
  className?: string;
  /** Optional inline style on the outer <section>. */
  style?: React.CSSProperties;
  /** Optional aria-label on the <section>; defaults to aria-labelledby on the heading. */
  ariaLabel?: string;
  /** Panel body content (supports Server Component children). */
  children: ReactNode;
};

export default function CollapsiblePanel({
  panelId,
  routeKey,
  title,
  headingId,
  badge,
  headerAction,
  className,
  style,
  ariaLabel,
  children,
}: CollapsiblePanelProps) {
  const pathname = usePathname() ?? "/";
  const autoId = useId();
  const resolvedRoute = routeKey ?? pathname;
  const storageKey = `${STORAGE_PREFIX}${resolvedRoute}:${panelId}`;
  const resolvedHeadingId = headingId ?? `${autoId}-heading`;
  const bodyId = `${autoId}-body`;

  const subscribe = useCallback(
    (onStoreChange: () => void) => subscribePanelStorage(storageKey, onStoreChange),
    [storageKey],
  );
  const getSnapshot = useCallback(() => readExpandedSnapshot(storageKey), [storageKey]);

  // Default to expanded on SSR and when no saved localStorage state exists.
  const expanded = useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);

  function toggle() {
    const next = !expanded;
    try {
      window.localStorage.setItem(storageKey, next ? "expanded" : "collapsed");
      window.dispatchEvent(new CustomEvent<string>(PANEL_STORAGE_EVENT, { detail: storageKey }));
    } catch {
      // Ignore storage write errors in restricted browsing contexts.
    }
  }

  const sectionClass = className ? `panel ${className}` : "panel";
  const toggleLabel = `${expanded ? "Collapse" : "Expand"} ${title}`;

  return (
    <section
      className={sectionClass}
      style={style}
      aria-label={ariaLabel}
      aria-labelledby={ariaLabel ? undefined : resolvedHeadingId}
      data-panel-id={panelId}
      data-collapsed={expanded ? undefined : "true"}
    >
      <div className="panel-head collapsible-head">
        <h2 id={resolvedHeadingId}>{title}</h2>
        <div className="collapsible-head-meta">
          {badge}
          {headerAction}
          <button
            type="button"
            className="panel-toggle-btn"
            aria-expanded={expanded}
            aria-controls={bodyId}
            aria-label={toggleLabel}
            title={toggleLabel}
            onClick={toggle}
          >
            <svg
              aria-hidden="true"
              className="panel-toggle-chevron"
              width="14"
              height="14"
              viewBox="0 0 20 20"
              fill="currentColor"
            >
              <path
                fillRule="evenodd"
                clipRule="evenodd"
                d="M5.23 7.21a.75.75 0 011.06.02L10 11.168l3.71-3.938a.75.75 0 111.08 1.04l-4.25 4.5a.75.75 0 01-1.08 0l-4.25-4.5a.75.75 0 01.02-1.06z"
              />
            </svg>
          </button>
        </div>
      </div>
      <div id={bodyId} className="collapsible-body" hidden={!expanded}>
        {children}
      </div>
    </section>
  );
}
