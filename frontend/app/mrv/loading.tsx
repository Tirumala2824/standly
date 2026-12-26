import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading MRV rounds"
      description="Loading active verification cycles, plot sampling metrics, and variance reports."
    />
  );
}
