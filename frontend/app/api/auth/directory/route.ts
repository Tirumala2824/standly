import { NextResponse } from "next/server";
import { getJSON } from "@/lib/api";
import { getSessionFromRequest } from "@/lib/auth";
import { buildAuthorizedDirectory, loadPolicy } from "@/lib/rbac";
import type { Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export async function GET(req: Request) {
  const session = getSessionFromRequest(req);
  if (!session) {
    return NextResponse.json({ detail: "Authentication required" }, { status: 401 });
  }

  const policy = loadPolicy();
  const backendEmployees = await getJSON<Employee[]>("/api/employees");
  const result = buildAuthorizedDirectory(
    policy,
    { name: session.name, team: session.team, roleId: session.roleId },
    backendEmployees
  );

  return NextResponse.json({
    actor: {
      name: session.name,
      email: session.email,
      team: session.team,
      roleId: session.roleId,
      roleLabel: result.actorRole.label,
      scope: result.actorRole.scope,
      permissions: result.actorRole.effectivePermissions,
      visibleRoleIds: result.actorRole.effectiveVisibleRoleIds,
    },
    totalUsersInSource: result.totalUsersInSource,
    visibleUsers: result.visibleUsers,
    hiddenUsersCount: result.hiddenUsersCount,
    hiddenRoles: result.hiddenRoles,
    roleCoverage: result.roleCoverage,
  });
}
