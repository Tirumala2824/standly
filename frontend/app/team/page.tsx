import type { Metadata } from "next";
import TeamRoster from "@/components/TeamRoster";
import EmployeeForm, { type UnlinkedAccountOption } from "@/components/EmployeeForm";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type DirectoryResponse } from "@/lib/rbac";
import type { AccountView } from "@/lib/types";
import { RoleTag } from "@/components/Tags";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Team",
};

export default async function TeamPage() {
  const { session, cookieHeader } = await requireSession("/team");
  const canAdd = hasPermission(session.permissions, "team:manage");
  const canCall = hasPermission(session.permissions, "calls:initiate");
  const canListAccounts =
    hasPermission(session.permissions, "accounts:manage") ||
    hasPermission(session.permissions, "roles:manage");

  const [dir, acctRes] = await Promise.all([
    getJSON<DirectoryResponse>("/api/auth/directory", cookieHeader),
    canAdd && canListAccounts
      ? getJSONOr<{ accounts: AccountView[] }>("/api/accounts", cookieHeader, { accounts: [] })
      : Promise.resolve(null),
  ]);

  const unlinkedAccounts: UnlinkedAccountOption[] = acctRes
    ? acctRes.accounts
        .filter((a) => a.active && !a.linkedEmployeeId)
        .map((a) => ({
          id: a.id,
          name: a.name,
          email: a.email,
          title: a.title,
          team: a.team,
        }))
    : dir.visibleUsers
        .filter((u) => !u.backendEmployeeId && u.accountId && u.email)
        .map((u) => ({
          id: u.accountId as string,
          name: u.name,
          email: u.email as string,
          title: u.title,
          team: u.team,
        }));

  return (
    <div className="stack-lg">
      <div className="hero-panel">
        <div className="page-meta">
          <span>
            <span className="mono">{dir.visibleUsers.length}</span> of <span className="mono">{dir.totalUsersInSource}</span> people visible
          </span>
          <span>
            <span className="mono">{dir.roleCoverage.filter((r) => r.visible).length}</span> of{" "}
            <span className="mono">{dir.roleCoverage.length}</span> roles
          </span>
          <RoleTag label={`${session.roleLabel} · ${session.scope} scope`} tone={session.roleTone} />
        </div>
        <h1>Team</h1>
        <p>Everyone your role can see, with their calling consent and window. Roles hidden from you are listed at the bottom with the reason.</p>
      </div>

      {canAdd ? (
        <section className="panel">
          <h2>Add engineer</h2>
          <EmployeeForm unlinkedAccounts={unlinkedAccounts} />
        </section>
      ) : (
        <div className="callout-dashed">
          Adding engineers needs the <code className="mono">team:manage</code> permission, which {session.roleLabel} does not have
        </div>
      )}

      {dir.visibleUsers.length === 0 ? (
        <div className="empty-box">No one is visible to this role</div>
      ) : (
        <TeamRoster
          users={dir.visibleUsers}
          roleCoverage={dir.roleCoverage}
          hiddenRoles={dir.hiddenRoles}
          canInitiateCall={canCall}
          canManageTeam={canAdd}
          unlinkedAccounts={unlinkedAccounts}
        />
      )}
    </div>
  );
}
