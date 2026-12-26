"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import type { ShellCounts } from "@/lib/data";

type Props = {
  counts: ShellCounts;
  operator: {
    name: string;
    role: string;
  };
};

function Brand() {
  return (
    <Link href="/" className="brand" aria-label="Verdo home">
      <span className="brand-mark" aria-hidden="true">
        <span />
        <span />
        <span />
      </span>
      <span className="brand-word">Verdo</span>
    </Link>
  );
}

export default function SiteHeader({ counts, operator }: Props) {
  const pathname = usePathname() ?? "/";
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

  const tabs: { href: string; label: string; count?: number; active: boolean }[] = [
    { href: "/", label: "Overview", active: pathname === "/" },
    { href: "/inventories", label: "Inventories", active: pathname.startsWith("/inventories") },
    { href: "/batches", label: "Batches", active: pathname.startsWith("/batches") },
    { href: "/orders", label: "Orders", count: counts.openOrders, active: pathname.startsWith("/orders") },
    { href: "/retirements", label: "Retirements", active: pathname.startsWith("/retirements") },
    { href: "/mrv", label: "MRV", count: counts.activeMrvRounds, active: pathname.startsWith("/mrv") },
    { href: "/partners", label: "Partners", active: pathname.startsWith("/partners") },
    { href: "/approvals", label: "Approvals", count: counts.pendingApprovals, active: pathname.startsWith("/approvals") },
    { href: "/audit", label: "Audit", active: pathname.startsWith("/audit") },
    { href: "/ask", label: "Ask", active: pathname.startsWith("/ask") },
  ];

  return (
    <header className="topbar" data-menu={menuOpen ? "open" : "closed"}>
      <div className="topbar-inner">
        <Brand />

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
            {tabs.map((tab) => (
              <Link
                key={tab.href}
                href={tab.href}
                className={`nav-tab${tab.active ? " active" : ""}`}
                aria-current={tab.active ? "page" : undefined}
              >
                <span>{tab.label}</span>
                {tab.count !== undefined && tab.count > 0 ? (
                  <span className="nav-count">{tab.count}</span>
                ) : null}
              </Link>
            ))}
          </nav>

          <div className="desk-operator" aria-label="Active desk operator">
            <strong>{operator.name}</strong>
            <span>{operator.role}</span>
          </div>
        </div>
      </div>
    </header>
  );
}
