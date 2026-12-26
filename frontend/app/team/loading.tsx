import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="table"
      label="Loading"
      heading="Loading desk directory…"
      description="Preparing operator roster, role visibility, and coverage tables."
    />
  );
}
