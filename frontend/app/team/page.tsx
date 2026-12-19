import TeamRoster from "@/components/TeamRoster";
import EmployeeForm from "@/components/EmployeeForm";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { buildAuthorizedDirectory, hasPermission, loadPolicy } from "@/lib/rbac";
import type { Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export default async function TeamPage() {
  const session = requireSession("/team");
  const policy = loadPolicy();
  const employees = await getJSON<Employee[]>("/api/employees");
  const dir = buildAuthorizedDirectory(
    policy,
    { name: session.name, team: session.team, roleId: session.roleId },
    employees
  );

  const canAdd = hasPermission(session.role, "team:manage");
  const canCall = hasPermission(session.role, "calls:initiate");

  return (
    <div className="stack-lg">
      <div className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">
            {dir.visibleUsers.length}/{dir.totalUsersInSource} users visible
          </span>
          <span className="sticker" style={{ background: session.role.tone }}>
            {session.role.label} · scope: {session.role.scope}
          </span>
          <span className="sticker">
            {dir.roleCoverage.filter((r) => r.visible).length}/{dir.roleCoverage.length} roles
          </span>
        </div>
        <h1>Directory</h1>
        <p>
          Every permitted role from the live policy store and database renders here. Any restricted role appears below with its reason.
        </p>
      </div>

      {canAdd ? (
        <section className="panel">
          <h2>Add engineer</h2>
          <EmployeeForm />
        </section>
      ) : (
        <div className="callout-dashed mono" style={{ fontSize: 12 }}>
          Add engineer action hidden — not permitted for role “{session.role.label}” (requires team:manage).
        </div>
      )}

      {dir.visibleUsers.length === 0 ? (
        <div className="empty-box">0 permitted users for this role.</div>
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
