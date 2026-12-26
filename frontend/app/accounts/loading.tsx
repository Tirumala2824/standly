import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="table"
      label="Loading"
      heading="Loading workspace accounts…"
      description="Preparing operator accounts, role assignments, and session status."
    />
  );
}
