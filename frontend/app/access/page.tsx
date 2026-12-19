import AccessRestricted from "@/components/AccessRestricted";
import RoleManager from "@/components/RoleManager";
import { requireSession } from "@/lib/auth";
import { hasPermission, loadPolicy, resolveAllRoles } from "@/lib/rbac";

export const dynamic = "force-dynamic";

export default function AccessPage() {
  const session = requireSession("/access");
  if (!hasPermission(session.role, "roles:manage")) {
    return (
      <AccessRestricted
        roleLabel={session.role.label}
        missingPermission="roles:manage"
        resource="Access & Role Policy"
      />
    );
  }

  const policy = loadPolicy();
  const roles = resolveAllRoles(policy);

  return (
    <div className="stack-lg">
      <header className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">{roles.length} active roles</span>
          <span className="sticker">{policy.permissions.length} permissions</span>
          <span className="sticker">policy-backed RBAC</span>
        </div>
        <h1>Access &amp; roles</h1>
        <p>
          Signed in as {session.name} ({session.role.label}). Roles and permissions are loaded dynamically from JSON policy storage on every request.
        </p>
      </header>

      <RoleManager roles={roles} permissionsCatalog={policy.permissions} />
    </div>
  );
}
