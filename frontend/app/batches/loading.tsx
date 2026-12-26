import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading credit batches"
      description="Loading registry batches, methodologies, buffer pools, and serial availability."
    />
  );
}
