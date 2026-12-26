import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="overview"
      label="Loading"
      heading="Loading Verdo credit batches…"
      description="Preparing synthetic ledger metrics, batch inventory, and MRV verification queues."
    />
  );
}
