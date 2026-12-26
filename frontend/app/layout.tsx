import type { Metadata } from "next";
import { IBM_Plex_Mono, IBM_Plex_Sans } from "next/font/google";
import "./globals.css";
import "./verdo.css";
import SiteHeader from "@/components/SiteHeader";
import { DESK_OPERATOR, getShellCounts } from "@/lib/data";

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
    default: "Verdo",
    template: "%s | Verdo",
  },
  description:
    "Daily carbon desk workspace for emissions inventories, credit batches, B2B orders, retirements, MRV rounds, partner accounts, approvals, and source-evidence audit trails.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  const counts = getShellCounts();

  return (
    <html lang="en" className={`${plexSans.variable} ${plexMono.variable}`}>
      <body>
        <a href="#main-content" className="skip-link">
          Skip to main content
        </a>
        <SiteHeader counts={counts} operator={DESK_OPERATOR} />
        <main id="main-content" tabIndex={-1} className="shell">
          {children}
        </main>
      </body>
    </html>
  );
}
