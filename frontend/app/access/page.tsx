import AccessRestricted from "@/components/AccessRestricted";
import RoleManager from "@/components/RoleManager";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type PermissionDef, type ResolvedRole } from "@/lib/rbac";

export const dynamic = "force-dynamic";

type RolesPayload = {
  permissions: PermissionDef[];
  roles: ResolvedRole[];
};

export default async function AccessPage() {
  const { session, cookieHeader } = await requireSession("/access");
  if (!hasPermission(session.permissions, "roles:manage")) {
    return (
      <AccessRestricted
        roleLabel={session.roleLabel}
        missingPermission="roles:manage"
        resource="Access & Role Policy"
      />
    );
  }

  const data = await getJSON<RolesPayload>("/api/rbac/roles", cookieHeader);

  return (
    <div className="stack-lg">
      <header className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">{data.roles.length} active roles</span>
          <span className="sticker">{data.permissions.length} permissions</span>
          <span className="sticker">FastAPI + SQLite RBAC</span>
        </div>
        <h1>Access &amp; roles</h1>
        <p>
          Signed in as {session.name} ({session.roleLabel}). Roles and permissions are stored and evaluated on FastAPI on every request.
        </p>
      </header>

      <RoleManager roles={data.roles} permissionsCatalog={data.permissions} />
    </div>
  );
}
