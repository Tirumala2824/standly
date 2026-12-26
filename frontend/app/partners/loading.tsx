import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading partner accounts"
      description="Loading corporate buyers, project developers, verifiers, and registry sub-accounts."
    />
  );
}
