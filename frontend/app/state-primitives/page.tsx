import type { Metadata } from "next";
import StatePrimitivesWorkbench from "@/components/StatePrimitivesWorkbench";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "State Primitives",
  robots: { index: false, follow: false },
};

export default async function StatePrimitivesPage({
  searchParams,
}: {
  searchParams: Promise<{ status?: string; query?: string; preview?: string; fail?: string }>;
}) {
  const sp = await searchParams;

  if (sp.fail === "1") {
    throw new Error("Simulated Verdo route failure for error boundary verification.");
  }

  return (
    <StatePrimitivesWorkbench
      initialStatus={sp.status ?? "all"}
      initialQuery={sp.query ?? ""}
      previewLoading={sp.preview === "loading"}
    />
  );
}
