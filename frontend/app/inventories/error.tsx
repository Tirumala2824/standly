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
      title="Could not load emissions inventories"
      description="An error occurred while reading the emissions inventory ledger."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
