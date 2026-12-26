"use client";

import RouteErrorPanel from "@/components/RouteErrorPanel";

export default function ErrorBoundary({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  return (
    <RouteErrorPanel
      error={error}
      reset={reset}
      routeLabel="Credit batch ledger"
      heading="Could not load credit batch ledger"
      description="Verdo encountered an error while loading this ledger view. The workspace header remains active — retry this view or return to the Verdo overview."
    />
  );
}
