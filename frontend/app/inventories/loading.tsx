import { VerdoLoadingState } from "@/components/verdo/StateViews";

export default function Loading() {
  return (
    <VerdoLoadingState
      title="Loading emissions inventories"
      description="Loading Scope 1, Scope 2, and Scope 3 facility emissions records."
    />
  );
}
