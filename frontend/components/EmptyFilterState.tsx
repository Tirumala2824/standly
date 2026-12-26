"use client";

import { usePathname, useRouter } from "next/navigation";
import { useState, useTransition } from "react";

export type EmptyFilterStateProps = {
  /** Heading for the zero-match state. */
  title?: string;
  /** Supporting text explaining why no rows matched. */
  description?: string;
  /** Label for the focusable reset control. */
  resetLabel?: string;
  /** Optional explicit URL to navigate to when resetting filters. */
  resetHref?: string;
  /** Optional list of URL query parameter keys to remove. When omitted, clears all URL search parameters. */
  filterParamKeys?: readonly string[];
  /** Optional client-side callback invoked when resetting local filter state. */
  onReset?: () => void;
  /** Whether to hide the reset action button (e.g. when no filters are active). */
  hideReset?: boolean;
  /** Explicit screen-reader status announcement for the empty state. */
  announcement?: string;
};

export default function EmptyFilterState({
  title = "No ledger records match these filters",
  description = "Clear active filter parameters to restore the full Verdo table view.",
  resetLabel = "Reset filters",
  resetHref,
  filterParamKeys,
  onReset,
  hideReset = false,
  announcement,
}: EmptyFilterStateProps) {
  const pathname = usePathname() ?? "/";
  const router = useRouter();
  const [pending, startTransition] = useTransition();
  const [resetNotice, setResetNotice] = useState<string>("");

  function handleReset() {
    setResetNotice("Clearing active filters.");
    if (onReset) {
      onReset();
    }

    startTransition(() => {
      if (resetHref) {
        router.replace(resetHref);
        return;
      }

      if (typeof window !== "undefined") {
        const params = new URLSearchParams(window.location.search);
        if (filterParamKeys && filterParamKeys.length > 0) {
          for (const key of filterParamKeys) {
            params.delete(key);
          }
        } else {
          for (const key of Array.from(params.keys())) {
            params.delete(key);
          }
        }
        const qs = params.toString();
        const nextUrl = qs ? `${pathname}?${qs}` : pathname;
        const currentUrl = `${pathname}${window.location.search}`;
        if (nextUrl !== currentUrl) {
          router.replace(nextUrl);
        }
      }
    });
  }

  const liveText = resetNotice || announcement || `${title}. 0 matching rows.`;

  return (
    <div className="verdo-empty-state">
      <p className="verdo-empty-title">{title}</p>
      <p className="verdo-empty-desc">{description}</p>
      {!hideReset ? (
        <div className="verdo-empty-actions">
          <button
            type="button"
            className="btn-ghost"
            onClick={handleReset}
            disabled={pending}
          >
            {pending ? "Resetting…" : resetLabel}
          </button>
        </div>
      ) : null}
      <div className="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {liveText}
      </div>
    </div>
  );
}
