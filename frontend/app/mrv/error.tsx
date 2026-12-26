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
      title="Could not load MRV rounds"
      description="An error occurred while reading MRV verification records."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
