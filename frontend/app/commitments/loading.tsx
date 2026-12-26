import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="table"
      label="Loading"
      heading="Loading commitments ledger…"
      description="Preparing delivery commitments, verification milestones, and status history."
    />
  );
}
