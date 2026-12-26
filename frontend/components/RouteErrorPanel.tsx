"use client";

import { useRouter } from "next/navigation";
import { useTransition } from "react";
import ActionLink from "@/components/ActionLink";
import { Tag } from "@/components/Tags";

export type RouteErrorPanelProps = {
  error: Error & { digest?: string };
  reset: () => void;
  /** Short label for the affected Verdo route (shown in the context tag). */
  routeLabel?: string;
  /** Primary heading displayed inside the error panel. */
  heading?: string;
  /** Recovery guidance displayed beneath the heading. */
  description?: string;
  /** Target path for returning to the Verdo overview. Defaults to "/". */
  overviewHref?: string;
  /** Link text for returning to the Verdo overview. */
  overviewLabel?: string;
};

export default function RouteErrorPanel({
  error,
  reset,
  routeLabel = "Verdo carbon desk",
  heading = "Could not load this ledger view",
  description = "Verdo encountered an unexpected problem while rendering this view. Retry loading the route or return to the Verdo overview.",
  overviewHref = "/",
  overviewLabel = "Back to Verdo overview",
}: RouteErrorPanelProps) {
  const router = useRouter();
  const [retrying, startTransition] = useTransition();

  function handleRetry() {
    startTransition(() => {
      router.refresh();
      reset();
    });
  }

  return (
    <section
      className="hero-panel verdo-error-panel"
      role="alert"
      aria-live="assertive"
      aria-atomic="true"
      aria-label={`${routeLabel} error`}
    >
      <div className="context-tags">
        <Tag tone="neg">View error</Tag>
        <Tag tone="quiet">{routeLabel}</Tag>
        {error.digest ? <Tag>Ref {error.digest}</Tag> : null}
      </div>
      <h1>{heading}</h1>
      <p>{description}</p>
      <div className="hero-actions form-actions">
        <button type="button" className="btn-ink" onClick={handleRetry} disabled={retrying}>
          {retrying ? "Retrying…" : "Try again"}
        </button>
        <ActionLink href={overviewHref} variant="pill" arrow="left" selfDescribing>
          {overviewLabel}
        </ActionLink>
      </div>
    </section>
  );
}
