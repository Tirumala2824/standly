"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import LogoutButton from "./LogoutButton";
import { RoleTag } from "./Tags";

type Props = {
  user: {
    name: string;
    roleLabel: string;
    roleTone: string;
    permissions: string[];
  } | null;
  visiblePeopleCount: number;
  callsCount: number;
};

function Brand({ href }: { href: string }) {
  return (
    <Link href={href} className="brand" aria-label="Standly home">
      <span className="brand-mark" aria-hidden="true">
        <span />
        <span />
        <span />
      </span>
      <span className="brand-word">Standly</span>
    </Link>
  );
}

export default function SiteHeader({ user, visiblePeopleCount, callsCount }: Props) {
  const pathname = usePathname() ?? "";
  const [openPath, setOpenPath] = useState<string | null>(null);
  const menuBtnRef = useRef<HTMLButtonElement>(null);
  const menuOpen = openPath === pathname;

  useEffect(() => {
    if (!menuOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpenPath(null);
        menuBtnRef.current?.focus();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [menuOpen]);

  if (pathname === "/login") {
    return (
      <header className="topbar">
        <div className="topbar-inner">
          <Brand href="/login" />
        </div>
      </header>
    );
  }

  const perms = new Set(user?.permissions ?? []);
  const canSeeExec = perms.has("executive:view");
  const canManageRoles = perms.has("roles:manage");
  const canManageAccounts = perms.has("accounts:manage") || canManageRoles;
  const canSeeIntegrations = perms.has("connectors:manage") || perms.has("skills:run");
  const canSeeCalls = perms.has("calls:read_all") || perms.has("calls:read_own");

  const tabs: { href: string; label: string; count?: number; active: boolean; show: boolean }[] = [
    { href: "/", label: "Today", active: pathname === "/" || pathname.startsWith("/items/"), show: true },
    { href: "/verdo", label: "Verdo", active: pathname.startsWith("/verdo"), show: true },
    { href: "/review", label: "Review", active: pathname.startsWith("/review"), show: true },
    { href: "/dependencies", label: "Blockers", active: pathname.startsWith("/dependencies"), show: true },
    { href: "/commitments", label: "Commitments", active: pathname.startsWith("/commitments"), show: true },
    { href: "/calls", label: "Calls", count: callsCount, active: pathname.startsWith("/calls"), show: canSeeCalls },
    { href: "/team", label: "Team", count: visiblePeopleCount, active: pathname.startsWith("/team"), show: true },
    { href: "/brief", label: "Brief", active: pathname.startsWith("/brief"), show: true },
    { href: "/ask", label: "Ask", active: pathname.startsWith("/ask"), show: perms.has("voice:use") },
    { href: "/me", label: "Me", active: pathname.startsWith("/me"), show: true },
    { href: "/executive", label: "Exec", active: pathname.startsWith("/executive"), show: canSeeExec },
    { href: "/integrations", label: "Integrations", active: pathname.startsWith("/integrations"), show: canSeeIntegrations },
    { href: "/accounts", label: "Accounts", active: pathname.startsWith("/accounts"), show: canManageAccounts },
    { href: "/access", label: "Roles", active: pathname.startsWith("/access"), show: canManageRoles },
  ];

  return (
    <header className="topbar" data-menu={menuOpen ? "open" : "closed"}>
      <div className="topbar-inner">
        <Brand href="/" />

        <button
          ref={menuBtnRef}
          type="button"
          className="menu-btn"
          aria-expanded={menuOpen}
          aria-controls="primary-nav"
          onClick={() => setOpenPath((cur) => (cur === pathname ? null : pathname))}
        >
          {menuOpen ? "Close" : "Menu"}
        </button>

        <div className="topbar-nav" id="primary-nav">
          <nav className="nav-tabs" aria-label="Primary">
            {tabs
              .filter((t) => t.show)
              .map((t) => (
                <Link
                  key={t.href}
                  href={t.href}
                  className={`nav-tab${t.active ? " active" : ""}`}
                  aria-current={t.active ? "page" : undefined}
                >
                  {t.label}
                  {t.count ? <span className="nav-count">{t.count}</span> : null}
                </Link>
              ))}
          </nav>

          {user && (
            <div className="topbar-user">
              <span className="topbar-name">{user.name}</span>
              <RoleTag label={user.roleLabel} tone={user.roleTone} />
              <LogoutButton />
            </div>
          )}
        </div>
      </div>
    </header>
  );
}
