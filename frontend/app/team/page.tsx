import type { Metadata } from "next";
import TeamRoster from "@/components/TeamRoster";
import EmployeeForm from "@/components/EmployeeForm";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type DirectoryResponse } from "@/lib/rbac";
import { RoleTag } from "@/components/Tags";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Team",
};

export default async function TeamPage() {
  const { session, cookieHeader } = await requireSession("/team");
  const dir = await getJSON<DirectoryResponse>("/api/auth/directory", cookieHeader);

  const canAdd = hasPermission(session.permissions, "team:manage");
  const canCall = hasPermission(session.permissions, "calls:initiate");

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
        <section id="add-engineer" className="panel">
          <h2>Add engineer</h2>
          <EmployeeForm />
        </section>
      ) : (
        <div className="callout-dashed">
          Adding engineers needs the <code className="mono">team:manage</code> permission, which {session.roleLabel} does not have
        </div>
      )}

      {dir.totalUsersInSource === 0 ? (
        <section className="panel" aria-labelledby="empty-roster-h">
          <div className="panel-head">
            <h2 id="empty-roster-h">Your team roster is empty</h2>
          </div>
          <p className="panel-sub">
            No engineers or accounts have been added to this workspace yet. Add an engineer above or import your team from a CSV file.
          </p>
          {canAdd ? (
            <div>
              <a href="#add-engineer" className="btn-ink">
                Add or import engineers
              </a>
            </div>
          ) : null}
        </section>
      ) : dir.visibleUsers.length === 0 ? (
        <div className="empty-box">No one is visible to this role</div>
      ) : (
        <TeamRoster
          users={dir.visibleUsers}
          roleCoverage={dir.roleCoverage}
          hiddenRoles={dir.hiddenRoles}
          canInitiateCall={canCall}
        />
      )}
    </div>
  );
}
