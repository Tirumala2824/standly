"use client";

import ActionLink from "@/components/ActionLink";
import { useRouter } from "next/navigation";
import { useEffect, useTransition } from "react";
import { Tag } from "@/components/Tags";

export default function ErrorBoundary({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  const router = useRouter();
  const [retrying, startTransition] = useTransition();

  useEffect(() => {
    console.error("[Standly ErrorBoundary]", {
      boundary: "route",
      name: error.name,
      message: error.message,
      digest: error.digest ?? null,
    });
  }, [error]);

  function handleRetry() {
    startTransition(() => {
      router.refresh();
      reset();
    });
  }

  return (
    <section className="hero-panel" role="alert" aria-label="Something went wrong">
      <div className="context-tags">
        <Tag tone="neg">Service issue</Tag>
        {error.digest ? <Tag>Ref {error.digest}</Tag> : null}
      </div>
      <h1>Could not load this view</h1>
      <p>
        Standly ran into a temporary problem reaching the service. Your data is safe — try again in a moment or return to the brief.
      </p>
      <div className="hero-actions form-actions">
        <button type="button" className="btn-ink" onClick={handleRetry} disabled={retrying}>
          {retrying ? "Retrying…" : "Try again"}
        </button>
        <ActionLink href="/" variant="pill" arrow="left" selfDescribing>
          Back to the brief
        </ActionLink>
      </div>
    </section>
  );
}
