import type { Metadata } from "next";
import { Suspense } from "react";
import VerdoAuditLog from "@/components/VerdoAuditLog";

export const metadata: Metadata = {
  title: "Audit Log | Verdo",
};

export default function VerdoAuditPage() {
  return (
    <Suspense fallback={<div className="empty-box">Loading audit log…</div>}>
      <VerdoAuditLog />
    </Suspense>
  );
}
