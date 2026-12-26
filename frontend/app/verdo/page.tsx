import type { Metadata } from "next";
import { Suspense } from "react";
import VerdoDesk from "@/components/VerdoDesk";

export const metadata: Metadata = {
  title: "Verdo Carbon Desk",
};

export default function VerdoPage() {
  return (
    <Suspense fallback={<div className="empty-box">Loading Verdo Carbon Desk…</div>}>
      <VerdoDesk />
    </Suspense>
  );
}
