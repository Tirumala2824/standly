import type { Metadata } from "next";
import { IBM_Plex_Mono, IBM_Plex_Sans } from "next/font/google";
import "./globals.css";
import "./product.css";
import { getJSONOr } from "@/lib/api";
import { getCookieHeader, getSessionFromBackend } from "@/lib/auth";
import SiteHeader from "@/components/SiteHeader";
import type { MetaSummary } from "@/lib/types";

const plexSans = IBM_Plex_Sans({
  subsets: ["latin"],
  weight: ["400", "500", "600"],
  variable: "--font-body",
  display: "swap",
});

const plexMono = IBM_Plex_Mono({
  subsets: ["latin"],
  weight: ["400", "500"],
  variable: "--font-mono",
  display: "swap",
});

export const metadata: Metadata = {
  title: {
    default: "Standly",
    template: "%s | Standly",
  },
  description: "AI voice standups that remember commitments, detect blockers and dependencies, and tell Tech Leads what needs attention, with the quote that proves it.",
};

export default async function RootLayout({ children }: { children: React.ReactNode }) {
  const cookieHeader = await getCookieHeader();
  const [session, meta] = cookieHeader
    ? await Promise.all([
        getSessionFromBackend(),
        getJSONOr<MetaSummary | null>("/api/meta/summary", cookieHeader, null),
      ])
    : [null, null];
  const visiblePeopleCount = session && meta ? meta.visible_people_count : 0;
  const callsCount = session && meta ? meta.calls_count : 0;

  return (
    <html lang="en" className={`${plexSans.variable} ${plexMono.variable}`}>
      <body>
        <a href="#main-content" className="skip-link">
          Skip to main content
        </a>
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
        />
        <main id="main-content" tabIndex={-1} className="shell">
          {children}
        </main>
      </body>
    </html>
  );
}
