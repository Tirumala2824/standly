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
      title="Could not load approvals queue"
      description="An error occurred while reading the approvals queue."
      digest={error.digest}
      onRetry={reset}
    />
  );
}
