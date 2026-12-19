import { NextResponse } from "next/server";
import { getSessionFromRequest } from "@/lib/auth";
import { hasPermission, loadPolicy, resolveAllRoles, savePolicy, type RoleDef } from "@/lib/rbac";

export const dynamic = "force-dynamic";

export async function GET() {
  const policy = loadPolicy();
  const roles = resolveAllRoles(policy);
  // Expose non-secret account metadata so the login screen renders dynamically from data.
  const accounts = policy.accounts.map((a) => {
    const r = roles.find((item) => item.id === a.roleId);
    return {
      id: a.id,
      name: a.name,
      email: a.email,
      title: a.title,
      team: a.team,
      roleId: a.roleId,
      roleLabel: r?.label ?? a.roleId,
      roleGroup: r?.group ?? "",
      roleTone: r?.tone ?? "#e7e9df",
    };
  });

  return NextResponse.json({
    permissions: policy.permissions,
    roles,
    accounts,
  });
}

export async function POST(req: Request) {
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

  let body: Partial<RoleDef> = {};
  try {
    body = (await req.json()) as Partial<RoleDef>;
  } catch {
    return NextResponse.json({ detail: "Invalid JSON body" }, { status: 400 });
  }

  const rawId = (body.id ?? "").trim().toLowerCase().replace(/[^a-z0-9_]/g, "_");
  const label = (body.label ?? "").trim();
  if (!rawId || !label) {
    return NextResponse.json({ detail: "Role id and label are required" }, { status: 400 });
  }

  const policy = loadPolicy();
  if (policy.roles.some((r) => r.id === rawId)) {
    return NextResponse.json({ detail: `Role "${rawId}" already exists` }, { status: 409 });
  }

  const newRole: RoleDef = {
    id: rawId,
    label,
    group: (body.group ?? "custom").trim(),
    tier: typeof body.tier === "number" ? body.tier : 50,
    inherits: Array.isArray(body.inherits) ? body.inherits : [],
    scope: body.scope === "all" || body.scope === "team" || body.scope === "self" ? body.scope : "team",
    visibleRoleIds: Array.isArray(body.visibleRoleIds) && body.visibleRoleIds.length > 0 ? body.visibleRoleIds : [rawId],
    tone: (body.tone ?? "#c8ff3e").trim(),
    permissions: Array.isArray(body.permissions) ? body.permissions : ["dashboard:view", "brief:read"],
  };

  policy.roles.push(newRole);
  savePolicy(policy);

  return NextResponse.json({ role: newRole, roles: resolveAllRoles(policy) }, { status: 201 });
}
