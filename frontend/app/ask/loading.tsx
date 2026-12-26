import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="ask"
      label="Loading"
      heading="Loading Verdo Ask…"
      description="Preparing query console, citation index, and voice controls."
    />
  );
}
