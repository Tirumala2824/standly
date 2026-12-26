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
      routeLabel="Verdo carbon desk"
      heading="Could not load this Verdo view"
      description="Verdo encountered a temporary error loading this carbon desk view. Retry the route or return to the Verdo overview."
    />
  );
}
