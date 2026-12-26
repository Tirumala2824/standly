import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="table"
      label="Loading"
      heading="Loading operations log…"
      description="Preparing recorded sessions, processing states, and verification links."
    />
  );
}
