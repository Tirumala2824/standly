import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="split"
      label="Loading"
      heading="Loading dependency map…"
      description="Preparing cross-batch dependencies and operational blockers."
    />
  );
}
