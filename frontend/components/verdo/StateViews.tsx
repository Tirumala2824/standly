import Link from "next/link";
import StatusTag from "./StatusTag";

export function VerdoLoadingState({
  title,
  description,
}: {
  title: string;
  description: string;
}) {
  return (
    <section className="verdo-state-box" role="status" aria-live="polite" aria-label={title}>
      <StatusTag tone="quiet">Loading</StatusTag>
      <h1>{title}</h1>
      <p>{description}</p>
      <div className="verdo-skeleton-list" aria-hidden="true">
        <div className="verdo-skeleton-row" />
        <div className="verdo-skeleton-row" />
        <div className="verdo-skeleton-row short" />
      </div>
    </section>
  );
}

export function VerdoErrorState({
  title,
  description,
  digest,
  onRetry,
}: {
  title: string;
  description: string;
  digest?: string;
  onRetry: () => void;
}) {
  return (
    <section className="verdo-state-box" role="alert" aria-label={title}>
      <div className="context-tags">
        <StatusTag tone="neg">View error</StatusTag>
        {digest ? <StatusTag tone="quiet">Ref {digest}</StatusTag> : null}
      </div>
      <h1>{title}</h1>
      <p>{description}</p>
      <div className="form-actions">
        <button type="button" className="btn-ink" onClick={onRetry}>
          Try again
        </button>
        <Link href="/" className="btn-ghost">
          Return to overview
        </Link>
      </div>
    </section>
  );
}

export function VerdoEmptyState({
  title,
  description,
  resetHref,
  resetLabel = "Clear filters",
}: {
  title: string;
  description: string;
  resetHref?: string;
  resetLabel?: string;
}) {
  return (
    <section className="verdo-state-box" aria-label={title}>
      <StatusTag tone="quiet">No matching records</StatusTag>
      <h2>{title}</h2>
      <p>{description}</p>
      {resetHref ? (
        <div className="form-actions">
          <Link href={resetHref} className="btn-ghost">
            {resetLabel}
          </Link>
        </div>
      ) : null}
    </section>
  );
}
