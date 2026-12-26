import type { Metadata } from "next";
import { IBM_Plex_Mono, IBM_Plex_Sans } from "next/font/google";
import "./globals.css";
import "./product.css";
import { getJSON } from "@/lib/api";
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
  let session = null;
  try {
    session = await getSessionFromBackend();
  } catch {
    // Keep shell resilient if backend is temporarily unreachable so route error.tsx can render.
  }
  let visiblePeopleCount = 0;
  let callsCount = 0;

  if (session) {
    const cookieHeader = await getCookieHeader();
    try {
      const meta = await getJSON<MetaSummary>("/api/meta/summary", cookieHeader);
      visiblePeopleCount = meta.visible_people_count;
      callsCount = meta.calls_count;
    } catch {
      // Keep shell resilient if backend is temporarily unreachable.
    }
  }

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
