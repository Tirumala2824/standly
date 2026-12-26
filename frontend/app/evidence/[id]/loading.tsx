import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading source evidence"
      description="Loading document provenance, SHA-256 integrity hash, and linked audit trail."
    />
  );
}
