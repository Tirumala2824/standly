import type { Metadata } from "next";
import AccessRestricted from "@/components/AccessRestricted";
import RoleManager from "@/components/RoleManager";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type PermissionDef, type ResolvedRole } from "@/lib/rbac";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Roles & Access",
};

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
        <div className="page-meta">
          <span>
            <span className="mono">{data.roles.length}</span> roles
          </span>
          <span>
            <span className="mono">{data.permissions.length}</span> permissions
          </span>
        </div>
        <h1>Access and roles</h1>
        <p>
          Who can see and do what. Every request is checked against these roles on the server, so a change here applies straight away.
        </p>
      </header>

      <RoleManager roles={data.roles} permissionsCatalog={data.permissions} />
    </div>
  );
}
