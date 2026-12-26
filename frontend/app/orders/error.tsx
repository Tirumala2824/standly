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
      title="Could not load B2B orders"
      description="An error occurred while reading the B2B orders ledger."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
