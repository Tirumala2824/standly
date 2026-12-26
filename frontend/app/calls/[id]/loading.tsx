import LoadingSkeleton from "@/components/LoadingSkeleton";

export default function Loading() {
  return (
    <LoadingSkeleton
      variant="detail"
      label="Loading"
      heading="Loading record detail…"
      description="Preparing source transcript, extracted fields, and verification evidence."
    />
  );
}
