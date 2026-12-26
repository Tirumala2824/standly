import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading audit log"
      description="Loading immutable desk decisions, timestamps, and cryptographic references."
    />
  );
}
