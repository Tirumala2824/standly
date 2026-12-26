import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="table"
      label="Loading"
      heading="Loading roles and access…"
      description="Preparing permission scopes and role visibility policies."
    />
  );
}
