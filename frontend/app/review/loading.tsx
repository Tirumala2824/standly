import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="split"
      label="Loading"
      heading="Loading Verdo review queue…"
      description="Preparing pending verifications, evidence citations, and approval controls."
    />
  );
}
