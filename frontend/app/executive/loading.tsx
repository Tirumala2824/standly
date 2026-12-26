import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="overview"
      label="Loading"
      heading="Loading executive overview…"
      description="Preparing portfolio KPIs, verification coverage, and summary tables."
    />
  );
}
