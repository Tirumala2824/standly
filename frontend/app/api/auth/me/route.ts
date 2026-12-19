import { NextResponse } from "next/server";
import { getSessionFromRequest } from "@/lib/auth";

export async function GET(req: Request) {
  const session = getSessionFromRequest(req);
  if (!session) {
    return NextResponse.json({ detail: "Authentication required" }, { status: 401 });
  }
  return NextResponse.json({
    accountId: session.accountId,
    email: session.email,
    name: session.name,
    title: session.title,
    team: session.team,
    roleId: session.roleId,
    roleLabel: session.role.label,
    roleGroup: session.role.group,
    scope: session.role.scope,
    permissions: session.role.effectivePermissions,
    visibleRoleIds: session.role.effectiveVisibleRoleIds,
  });
}
