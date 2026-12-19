"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";

export default function SiteHeader() {
  const pathname = usePathname() ?? "";
  const isBrief = pathname === "/" || pathname.startsWith("/items/");
  const isTeam = pathname.startsWith("/team") || pathname.startsWith("/calls/");

  return (
    <header className="site-header">
      <div className="site-header-inner">
        <Link href="/" className="brand-link">
          <span className="brand-mark" aria-hidden="true" />
          <span className="brand-name">Standly</span>
          <span className="brand-tag">Your team&apos;s daily progress. Without the daily meeting.</span>
        </Link>
        <nav className="site-nav" aria-label="Primary navigation">
          <Link href="/" className={`nav-link${isBrief ? " active" : ""}`}>
            Brief
          </Link>
          <Link href="/team" className={`nav-link${isTeam ? " active" : ""}`}>
            Team &amp; calls
          </Link>
        </nav>
      </div>
    </header>
  );
}
