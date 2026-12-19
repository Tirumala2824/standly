import type { Metadata } from "next";
import { Plus_Jakarta_Sans, Space_Mono, Syne } from "next/font/google";
import "./globals.css";
import { getJSON } from "@/lib/api";
import SiteHeader from "@/components/SiteHeader";
import type { CallRecord, Employee, UpdateRow } from "@/lib/types";

const syne = Syne({
  subsets: ["latin"],
  variable: "--font-display",
  display: "swap",
});

const plusJakarta = Plus_Jakarta_Sans({
  subsets: ["latin"],
  variable: "--font-body",
  display: "swap",
});

const spaceMono = Space_Mono({
  subsets: ["latin"],
  weight: ["400", "700"],
  variable: "--font-mono",
  display: "swap",
});

export const metadata: Metadata = {
  title: "Standly — Voice Brief",
  description: "Your team's daily progress. Without the daily meeting.",
};

export default async function RootLayout({ children }: { children: React.ReactNode }) {
  let peopleCount = 0;
  let callsCount = 0;
  let latestDate = "";

  try {
    const [employees, calls, updates] = await Promise.all([
      getJSON<Employee[]>("/api/employees"),
      getJSON<CallRecord[]>("/api/calls"),
      getJSON<UpdateRow[]>("/api/updates"),
    ]);
    peopleCount = employees.length;
    callsCount = calls.length;
    latestDate = updates.reduce<string>((m, u) => (!m || u.update_date > m ? u.update_date : m), "");
  } catch {
    // Keep header resilient if backend is temporarily unreachable during static error pages.
  }

  return (
    <html lang="en" className={`${syne.variable} ${plusJakarta.variable} ${spaceMono.variable}`}>
      <body>
        <SiteHeader peopleCount={peopleCount} callsCount={callsCount} latestDate={latestDate} />
        <main className="shell">{children}</main>
      </body>
    </html>
  );
}
