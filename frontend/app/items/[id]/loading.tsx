import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="detail"
      label="Loading"
      heading="Loading ledger item…"
      description="Preparing item metadata, source evidence, and review controls."
    />
  );
}
