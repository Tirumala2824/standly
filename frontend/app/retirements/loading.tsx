import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading retirements"
      description="Loading registry retirement instructions, serial ranges, and certificates."
    />
  );
}
