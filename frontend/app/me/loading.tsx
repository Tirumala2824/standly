import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="detail"
      label="Loading"
      heading="Loading operator view…"
      description="Preparing assigned items, recent activity, and self-service controls."
    />
  );
}
