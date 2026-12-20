"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import LogoutButton from "./LogoutButton";

type Props = {
  user: {
    name: string;
    roleLabel: string;
    roleTone: string;
    permissions: string[];
  } | null;
  visiblePeopleCount: number;
  callsCount: number;
  latestDate: string;
};

export default function SiteHeader({ user, visiblePeopleCount, callsCount, latestDate }: Props) {
  const pathname = usePathname() ?? "";
  if (pathname === "/login") {
    return (
      <header className="topbar">
        <div className="topbar-inner">
          <Link href="/login" className="brand">
            <span className="brand-badge" aria-hidden="true">
              <span className="brand-bars">
                <span />
                <span />
                <span />
              </span>
            </span>
            <span className="brand-word">Standly</span>
          </Link>
        </div>
      </header>
    );
  }

  const perms = new Set(user?.permissions ?? []);
  const canSeeExec = perms.has("executive:view");
  const canManageRoles = perms.has("roles:manage");
  const canSeeCalls = perms.has("calls:read_all") || perms.has("calls:read_own");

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
          <Link href="/" className={`nav-pill${pathname === "/" || pathname.startsWith("/items/") ? " active" : ""}`}>
            Brief
          </Link>
          <Link href="/team" className={`nav-pill${pathname.startsWith("/team") ? " active" : ""}`}>
            Team
            {visiblePeopleCount > 0 ? <span className="nav-count">{visiblePeopleCount}</span> : null}
          </Link>
          {canSeeCalls && (
            <Link href="/calls" className={`nav-pill${pathname.startsWith("/calls") ? " active" : ""}`}>
              Calls
              {callsCount > 0 ? <span className="nav-count">{callsCount}</span> : null}
            </Link>
          )}
          {canSeeExec && (
            <Link href="/executive" className={`nav-pill${pathname.startsWith("/executive") ? " active" : ""}`}>
              Exec
            </Link>
          )}
          {canManageRoles && (
            <Link href="/access" className={`nav-pill${pathname.startsWith("/access") ? " active" : ""}`}>
              Roles
            </Link>
          )}
          {user && (
            <>
              <span className="sticker" style={{ background: user.roleTone }}>
                {user.roleLabel}
              </span>
              <LogoutButton />
            </>
          )}
        </nav>
      </div>
    </header>
  );
}
