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
      routeLabel="Ledger item"
      heading="Could not load ledger item"
      description="Verdo encountered an error while loading this route. The workspace header remains active — retry this view or return to the Verdo overview."
    />
  );
}
