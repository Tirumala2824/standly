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
      title="Could not load partner accounts"
      description="An error occurred while reading the counterparty directory."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
