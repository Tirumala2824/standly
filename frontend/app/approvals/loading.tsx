import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading approvals queue"
      description="Loading pending retirement instructions, high-volume allocations, and MRV sign-offs."
    />
  );
}
