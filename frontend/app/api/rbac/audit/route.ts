import { NextResponse } from "next/server";
import { getJSON } from "@/lib/api";
import { getSessionFromRequest } from "@/lib/auth";
import { buildAuthorizedDirectory, hasPermission, loadPolicy } from "@/lib/rbac";
import type { Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export async function GET(req: Request) {
  const session = getSessionFromRequest(req);
  if (!session) {
    return NextResponse.json({ detail: "Authentication required" }, { status: 401 });
  }
  if (!hasPermission(session.role, "audit:read")) {
    return NextResponse.json(
      { detail: `Forbidden: role "${session.role.label}" lacks permission "audit:read"` },
      { status: 403 }
    );
  }

  const policy = loadPolicy();
  const backendEmployees = await getJSON<Employee[]>("/api/employees");
  const directory = buildAuthorizedDirectory(
    policy,
    { name: session.name, team: session.team, roleId: session.roleId },
    backendEmployees
  );

  const missingRoles = directory.roleCoverage.filter((r) => !r.visible);
  return NextResponse.json({
    actor: {
      name: session.name,
      roleId: session.roleId,
      roleLabel: directory.actorRole.label,
      scope: directory.actorRole.scope,
    },
    definedRoleCount: policy.roles.length,
    visibleRoleCount: directory.roleCoverage.filter((r) => r.visible).length,
    missingRoles: missingRoles.map((m) => ({ roleId: m.roleId, roleLabel: m.roleLabel, reason: m.reason })),
    roleCoverage: directory.roleCoverage,
    totalUsersInSource: directory.totalUsersInSource,
    visibleUsersCount: directory.visibleUsers.length,
  });
}
