import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="overview"
      label="Loading"
      heading="Loading Verdo carbon desk…"
      description="Preparing ledger metrics, batch inventory, and active review queues."
    />
  );
}
