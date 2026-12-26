import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="detail"
      label="Loading"
      heading="Loading desk summary…"
      description="Preparing daily Verdo carbon desk metrics and ledger notes."
    />
  );
}
