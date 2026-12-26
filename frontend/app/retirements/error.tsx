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
      title="Could not load retirements"
      description="An error occurred while reading the retirement ledger."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
