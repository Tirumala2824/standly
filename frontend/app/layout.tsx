import type { Metadata } from "next";
import Link from "next/link";
import "./globals.css";

export const metadata: Metadata = {
  title: "Standly — Team Intelligence",
  description: "Your team's daily progress. Without the daily meeting.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <body>
        <header className="top">
          <div>
            <div className="brand">Standly</div>
            <div className="tag">Your team&apos;s daily progress. Without the daily meeting.</div>
          </div>
          <nav>
            <Link href="/">Dashboard</Link>
            <Link href="/team">Team &amp; calls</Link>
          </nav>
        </header>
        <main>{children}</main>
      </body>
    </html>
  );
}
