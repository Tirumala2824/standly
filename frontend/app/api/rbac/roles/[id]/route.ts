import { NextResponse } from "next/server";
import { getSessionFromRequest } from "@/lib/auth";
import { hasPermission, loadPolicy, resolveAllRoles, savePolicy } from "@/lib/rbac";

export async function DELETE(req: Request, { params }: { params: { id: string } }) {
  const session = getSessionFromRequest(req);
  if (!session) {
    return NextResponse.json({ detail: "Authentication required" }, { status: 401 });
  }
  if (!hasPermission(session.role, "roles:manage")) {
    return NextResponse.json(
      { detail: `Forbidden: role "${session.role.label}" lacks permission "roles:manage"` },
      { status: 403 }
    );
  }

  const policy = loadPolicy();
  const idx = policy.roles.findIndex((r) => r.id === params.id);
  if (idx === -1) {
    return NextResponse.json({ detail: `Role "${params.id}" not found` }, { status: 404 });
  }
  if (policy.accounts.some((a) => a.roleId === params.id)) {
    return NextResponse.json(
      { detail: `Cannot delete role "${params.id}" while accounts still reference it` },
      { status: 409 }
    );
  }

  policy.roles.splice(idx, 1);
  savePolicy(policy);
  return NextResponse.json({ deleted: params.id, roles: resolveAllRoles(policy) });
}
