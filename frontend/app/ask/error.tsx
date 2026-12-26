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
      title="Could not load Ask Verdo"
      description="An error occurred while querying the carbon desk ledger."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
