"use client";

import { VerdoErrorState } from "@/components/verdo/StateViews";

export default function Error({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  return (
    <VerdoErrorState
      title="Could not load source evidence"
      description="An error occurred while reading this evidence provenance record."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
