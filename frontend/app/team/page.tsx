import TeamRoster from "@/components/TeamRoster";
import EmployeeForm from "@/components/EmployeeForm";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type DirectoryResponse } from "@/lib/rbac";

export const dynamic = "force-dynamic";

export default async function TeamPage() {
  const { session, cookieHeader } = await requireSession("/team");
  const dir = await getJSON<DirectoryResponse>("/api/auth/directory", cookieHeader);

  const canAdd = hasPermission(session.permissions, "team:manage");
  const canCall = hasPermission(session.permissions, "calls:initiate");

  return (
    <div className="stack-lg">
      <div className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">
            {dir.visibleUsers.length}/{dir.totalUsersInSource} users visible
          </span>
          <span className="sticker" style={{ background: session.roleTone }}>
            {session.roleLabel} · scope: {session.scope}
          </span>
          <span className="sticker">
            {dir.roleCoverage.filter((r) => r.visible).length}/{dir.roleCoverage.length} roles
          </span>
        </div>
        <h1>Directory</h1>
        <p>
          Every permitted role from FastAPI &amp; SQLite renders here. Any restricted role appears below with its reason.
        </p>
      </div>

      {canAdd ? (
        <section className="panel">
          <h2>Add engineer</h2>
          <EmployeeForm />
        </section>
      ) : (
        <div className="callout-dashed mono" style={{ fontSize: 12 }}>
          Add engineer action hidden — not permitted for role “{session.roleLabel}” (requires team:manage).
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
