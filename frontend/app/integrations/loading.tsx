import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="split"
      label="Loading"
      heading="Loading integrations…"
      description="Preparing connected registries, extensions, and sync diagnostics."
    />
  );
}
