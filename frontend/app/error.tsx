"use client";

import { VerdoErrorState } from "@/components/verdo/StateViews";

export default function ErrorBoundary({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  return (
    <VerdoErrorState
      title="Could not load Verdo carbon desk"
      description="An unexpected error interrupted rendering this view. Retry the request or return to the daily overview."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
