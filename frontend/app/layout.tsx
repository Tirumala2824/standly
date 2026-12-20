import type { Metadata } from "next";
import { Plus_Jakarta_Sans, Space_Mono, Syne } from "next/font/google";
import "./globals.css";
import { getJSON } from "@/lib/api";
import { getCookieHeader, getSessionFromBackend } from "@/lib/auth";
import type { DirectoryResponse } from "@/lib/rbac";
import SiteHeader from "@/components/SiteHeader";
import type { CallRecord, UpdateRow } from "@/lib/types";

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
  const session = await getSessionFromBackend();
  let visiblePeopleCount = 0;
  let callsCount = 0;
  let latestDate = "";

  if (session) {
    const cookieHeader = getCookieHeader();
    try {
      const [dir, calls, updates] = await Promise.all([
        getJSON<DirectoryResponse>("/api/auth/directory", cookieHeader),
        getJSON<CallRecord[]>("/api/calls", cookieHeader).catch(() => [] as CallRecord[]),
        getJSON<UpdateRow[]>("/api/updates", cookieHeader),
      ]);
      visiblePeopleCount = dir.visibleUsers.length;
      callsCount = calls.length;
      latestDate = updates.reduce<string>((m, u) => (!m || u.update_date > m ? u.update_date : m), "");
    } catch {
      // Keep shell resilient if backend is temporarily unreachable.
    }
  }

  return (
    <html lang="en" className={`${syne.variable} ${plusJakarta.variable} ${spaceMono.variable}`}>
      <body>
        <SiteHeader
          user={
            session
              ? {
                  name: session.name,
                  roleLabel: session.roleLabel,
                  roleTone: session.roleTone,
                  permissions: session.permissions,
                }
              : null
          }
          visiblePeopleCount={visiblePeopleCount}
          callsCount={callsCount}
          latestDate={latestDate}
        />
        <main className="shell">{children}</main>
      </body>
    </html>
  );
}
