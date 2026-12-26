import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading B2B orders"
      description="Loading corporate buyer allocations, unit prices, and settlement status."
    />
  );
}
