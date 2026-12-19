import type { Metadata } from "next";
import { Plus_Jakarta_Sans, Space_Mono, Syne } from "next/font/google";
import "./globals.css";
import { getJSON } from "@/lib/api";
import { getSessionFromCookies } from "@/lib/auth";
import { buildAuthorizedDirectory, hasPermission, loadPolicy } from "@/lib/rbac";
import SiteHeader from "@/components/SiteHeader";
import type { CallRecord, Employee, UpdateRow } from "@/lib/types";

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
  title: "Standly — Role-Scoped Voice Brief",
  description: "Your team's daily progress. Without the daily meeting.",
};

export default async function RootLayout({ children }: { children: React.ReactNode }) {
  const session = getSessionFromCookies();
  let visiblePeopleCount = 0;
  let callsCount = 0;
  let latestDate = "";

  if (session) {
    try {
      const policy = loadPolicy();
      const [employees, calls, updates] = await Promise.all([
        getJSON<Employee[]>("/api/employees"),
        getJSON<CallRecord[]>("/api/calls"),
        getJSON<UpdateRow[]>("/api/updates"),
      ]);
      const dir = buildAuthorizedDirectory(
        policy,
        { name: session.name, team: session.team, roleId: session.roleId },
        employees
      );
      visiblePeopleCount = dir.visibleUsers.length;
      callsCount = hasPermission(session.role, "calls:read_all")
        ? calls.length
        : calls.filter((c) => c.employee_name.toLowerCase() === session.name.toLowerCase()).length;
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
                  roleLabel: session.role.label,
                  roleTone: session.role.tone,
                  permissions: session.role.effectivePermissions,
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
