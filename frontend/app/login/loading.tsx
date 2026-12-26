import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="split"
      label="Loading"
      heading="Loading Verdo sign in…"
      description="Preparing workspace authentication controls."
    />
  );
}
