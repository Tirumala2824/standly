"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";

type Props = {
  peopleCount: number;
  callsCount: number;
  latestDate: string;
};

export default function SiteHeader({ peopleCount, callsCount, latestDate }: Props) {
  const pathname = usePathname() ?? "";
  const isBrief = pathname === "/" || pathname.startsWith("/items/");
  const isTeam = pathname.startsWith("/team");
  const isCalls = pathname.startsWith("/calls");

  return (
    <header className="topbar">
      <div className="topbar-inner">
        <Link href="/" className="brand">
          <span className="brand-badge" aria-hidden="true">
            <span className="brand-bars">
              <span />
              <span />
              <span />
            </span>
          </span>
          <span className="brand-word">Standly</span>
          {latestDate ? <span className="brand-sub">{latestDate}</span> : null}
        </Link>

        <nav className="nav-pills" aria-label="Primary">
          <Link href="/" className={`nav-pill${isBrief ? " active" : ""}`}>
            Brief
          </Link>
          <Link href="/team" className={`nav-pill${isTeam ? " active" : ""}`}>
            Team
            {peopleCount > 0 ? <span className="nav-count">{peopleCount}</span> : null}
          </Link>
          <Link href="/calls" className={`nav-pill${isCalls ? " active" : ""}`}>
            Calls
            {callsCount > 0 ? <span className="nav-count">{callsCount}</span> : null}
          </Link>
        </nav>
      </div>
    </header>
  );
}
