import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

export type PermissionDef = {
  key: string;
  label: string;
};

export type RoleRule = {
  roleId: string;
  match: string[];
};

export type RoleDef = {
  id: string;
  label: string;
  group: string;
  tier: number;
  inherits: string[];
  scope: "all" | "team" | "self";
  visibleRoleIds: string[];
  tone: string;
  permissions: string[];
};

export type AccountRecord = {
  id: string;
  name: string;
  email: string;
  title: string;
  team: string;
  roleId: string;
  passcodeHash: string;
  source: string;
};

export type RawAccountRecord = {
  id: string;
  name: string;
  email: string;
  title: string;
  team: string;
  roleId: string;
  passcode?: string;
  passcodeHash?: string;
  passwordHash?: string;
  source: string;
};

export type RbacPolicy = {
  permissions: PermissionDef[];
  roleRules: RoleRule[];
  defaultRoleId: string;
  roles: RoleDef[];
  accounts: RawAccountRecord[];
};

export type ResolvedRole = RoleDef & {
  effectivePermissions: string[];
  effectiveVisibleRoleIds: string[];
};

export type DirectoryUser = {
  id: string;
  name: string;
  title: string;
  team: string;
  roleId: string;
  roleLabel: string;
  roleGroup: string;
  roleTier: number;
  roleTone: string;
  source: "backend_api" | "policy_directory" | "both";
  phone?: string;
  email?: string;
  consent?: boolean;
  callingWindow?: string;
  backendEmployeeId?: number;
};

export type HiddenRoleReport = {
  roleId: string;
  roleLabel: string;
  roleGroup: string;
  count: number;
  reason: string;
};

export type RoleCoverageItem = {
  roleId: string;
  roleLabel: string;
  roleGroup: string;
  roleTier: number;
  roleTone: string;
  totalCount: number;
  visibleCount: number;
  hiddenCount: number;
  visible: boolean;
  reason: string | null;
};

const POLICY_PATH = path.join(process.cwd(), "config", "rbac-policy.json");

export function loadPolicy(): RbacPolicy {
  const raw = fs.readFileSync(POLICY_PATH, "utf-8");
  return JSON.parse(raw) as RbacPolicy;
}

export function savePolicy(policy: RbacPolicy): void {
  fs.writeFileSync(POLICY_PATH, JSON.stringify(policy, null, 2) + "\n", "utf-8");
}

export function hashSecret(secret: string, salt?: string): string {
  const actualSalt = salt ?? crypto.randomBytes(16).toString("hex");
  const hash = crypto.scryptSync(secret, actualSalt, 32).toString("hex");
  return `${actualSalt}:${hash}`;
}

export function verifySecret(secret: string, stored: string): boolean {
  const [salt, key] = stored.split(":");
  if (!salt || !key) return false;
  const derived = crypto.scryptSync(secret, salt, 32);
  const keyBuf = Buffer.from(key, "hex");
  if (derived.length !== keyBuf.length) return false;
  return crypto.timingSafeEqual(derived, keyBuf);
}

/** Resolves role inheritance graph at runtime (cycle-safe). */
export function resolveRole(policy: RbacPolicy, roleId: string): ResolvedRole | null {
  const roleMap = new Map(policy.roles.map((r) => [r.id, r]));
  const base = roleMap.get(roleId);
  if (!base) return null;

  const permSet = new Set<string>();
  const visSet = new Set<string>();
  const visited = new Set<string>();

  const walk = (id: string) => {
    if (visited.has(id)) return;
    visited.add(id);
    const r = roleMap.get(id);
    if (!r) return;
    for (const p of r.permissions) permSet.add(p);
    for (const v of r.visibleRoleIds) visSet.add(v);
    for (const parent of r.inherits) walk(parent);
  };

  walk(roleId);

  return {
    ...base,
    effectivePermissions: Array.from(permSet).sort(),
    effectiveVisibleRoleIds: visSet.has("*") ? ["*"] : Array.from(visSet).sort(),
  };
}

export function resolveAllRoles(policy: RbacPolicy): ResolvedRole[] {
  return policy.roles
    .map((r) => resolveRole(policy, r.id))
    .filter((r): r is ResolvedRole => r !== null)
    .sort((a, b) => b.tier - a.tier || a.label.localeCompare(b.label));
}

export function hasPermission(role: ResolvedRole | null, permission: string): boolean {
  if (!role) return false;
  return role.effectivePermissions.includes(permission);
}

/** Maps a backend employee role string to a policy roleId dynamically via roleRules. */
export function classifyEmployeeRole(policy: RbacPolicy, roleText: string | null): RoleDef {
  const hay = (roleText ?? "").toLowerCase();
  for (const rule of policy.roleRules) {
    if (rule.match.some((m) => hay.includes(m.toLowerCase()))) {
      const found = policy.roles.find((r) => r.id === rule.roleId);
      if (found) return found;
    }
  }
  return (
    policy.roles.find((r) => r.id === policy.defaultRoleId) ??
    policy.roles[policy.roles.length - 1]
  );
}

export function parseTeamFromRole(roleText: string | null): string {
  if (!roleText) return "";
  const parts = roleText.split("·").map((s) => s.trim());
  return parts.length > 1 ? parts[parts.length - 1] : "";
}

/**
 * Evaluates whether `actor` may see `targetUser` based strictly on runtime policy data.
 * Always returns an explicit reason string when access is denied — never silent omission.
 */
export function evaluateUserVisibility(
  actorRole: ResolvedRole,
  actorName: string,
  actorTeam: string,
  target: DirectoryUser
): { allowed: boolean; reason: string | null } {
  const seesAllRoles = actorRole.effectiveVisibleRoleIds.includes("*");
  if (!seesAllRoles && !actorRole.effectiveVisibleRoleIds.includes(target.roleId)) {
    return {
      allowed: false,
      reason: `Not permitted for role "${actorRole.label}" — requires visibility of "${target.roleLabel}"`,
    };
  }

  if (actorRole.scope === "all") {
    return { allowed: true, reason: null };
  }

  if (actorRole.scope === "team") {
    if (target.team && actorTeam && target.team.toLowerCase() === actorTeam.toLowerCase()) {
      return { allowed: true, reason: null };
    }
    if (target.name.toLowerCase() === actorName.toLowerCase()) {
      return { allowed: true, reason: null };
    }
    return {
      allowed: false,
      reason: `Not permitted for scope "team" (${actorTeam || "unassigned"}) — record belongs to "${target.team || "other team"}"`,
    };
  }

  // scope === "self"
  if (target.name.toLowerCase() === actorName.toLowerCase()) {
    return { allowed: true, reason: null };
  }
  return {
    allowed: false,
    reason: `Not permitted for scope "self" — "${actorRole.label}" can only view their own record`,
  };
}

/**
 * Builds the complete unified directory from live FastAPI employees + policy org accounts,
 * then applies runtime RBAC filtering and produces explicit hidden-role reasons and coverage audit.
 */
export function buildAuthorizedDirectory(
  policy: RbacPolicy,
  actor: { name: string; team: string; roleId: string },
  backendEmployees: {
    id: number;
    name: string;
    phone: string;
    role: string | null;
    consent: boolean;
    calling_window_start: string;
    calling_window_end: string;
  }[]
) {
  const actorRole = resolveRole(policy, actor.roleId);
  if (!actorRole) {
    throw new Error(`Role "${actor.roleId}" not found in RBAC policy`);
  }

  const roleMap = new Map(policy.roles.map((r) => [r.id, r]));
  const merged = new Map<string, DirectoryUser>();

  // 1. Add all live backend employees, classifying each via dynamic roleRules
  for (const e of backendEmployees) {
    const matchedRole = classifyEmployeeRole(policy, e.role);
    const key = e.name.trim().toLowerCase();
    merged.set(key, {
      id: `emp-${e.id}`,
      name: e.name,
      title: e.role ?? matchedRole.label,
      team: parseTeamFromRole(e.role),
      roleId: matchedRole.id,
      roleLabel: matchedRole.label,
      roleGroup: matchedRole.group,
      roleTier: matchedRole.tier,
      roleTone: matchedRole.tone,
      source: "backend_api",
      phone: e.phone,
      consent: e.consent,
      callingWindow: `${e.calling_window_start}–${e.calling_window_end}`,
      backendEmployeeId: e.id,
    });
  }

  // 2. Merge all organization leader/executive/policy accounts (deduping by name while preserving role info)
  for (const acc of policy.accounts) {
    const r = roleMap.get(acc.roleId) ?? classifyEmployeeRole(policy, acc.title);
    const key = acc.name.trim().toLowerCase();
    const existing = merged.get(key);
    if (existing) {
      merged.set(key, {
        ...existing,
        email: acc.email,
        source: "both",
        roleId: r.tier >= existing.roleTier ? r.id : existing.roleId,
        roleLabel: r.tier >= existing.roleTier ? r.label : existing.roleLabel,
        roleGroup: r.tier >= existing.roleTier ? r.group : existing.roleGroup,
        roleTier: Math.max(r.tier, existing.roleTier),
        roleTone: r.tier >= existing.roleTier ? r.tone : existing.roleTone,
        team: existing.team || acc.team,
      });
    } else {
      merged.set(key, {
        id: acc.id,
        name: acc.name,
        title: acc.title,
        team: acc.team,
        roleId: r.id,
        roleLabel: r.label,
        roleGroup: r.group,
        roleTier: r.tier,
        roleTone: r.tone,
        source: "policy_directory",
        email: acc.email,
      });
    }
  }

  const allUsers = Array.from(merged.values()).sort(
    (a, b) => b.roleTier - a.roleTier || a.name.localeCompare(b.name)
  );

  const visibleUsers: DirectoryUser[] = [];
  const hiddenByRoleMap = new Map<string, { role: RoleDef; count: number; reasons: Set<string> }>();
  const totalsByRole = new Map<string, number>();
  const visibleByRole = new Map<string, number>();

  for (const u of allUsers) {
    totalsByRole.set(u.roleId, (totalsByRole.get(u.roleId) ?? 0) + 1);
    const verdict = evaluateUserVisibility(actorRole, actor.name, actor.team, u);
    if (verdict.allowed) {
      visibleUsers.push(u);
      visibleByRole.set(u.roleId, (visibleByRole.get(u.roleId) ?? 0) + 1);
    } else {
      const r = roleMap.get(u.roleId)!;
      const entry = hiddenByRoleMap.get(u.roleId) ?? { role: r, count: 0, reasons: new Set<string>() };
      entry.count += 1;
      if (verdict.reason) entry.reasons.add(verdict.reason);
      hiddenByRoleMap.set(u.roleId, entry);
    }
  }

  const hiddenRoles: HiddenRoleReport[] = Array.from(hiddenByRoleMap.values())
    .sort((a, b) => b.role.tier - a.role.tier)
    .map((e) => ({
      roleId: e.role.id,
      roleLabel: e.role.label,
      roleGroup: e.role.group,
      count: e.count,
      reason: Array.from(e.reasons).join(" · "),
    }));

  const seesAllRoles = actorRole.effectiveVisibleRoleIds.includes("*");
  const roleCoverage: RoleCoverageItem[] = policy.roles
    .slice()
    .sort((a, b) => b.tier - a.tier || a.label.localeCompare(b.label))
    .map((r) => {
      const totalCount = totalsByRole.get(r.id) ?? 0;
      const visibleCount = visibleByRole.get(r.id) ?? 0;
      const hiddenCount = Math.max(0, totalCount - visibleCount);
      const roleAllowed = seesAllRoles || actorRole.effectiveVisibleRoleIds.includes(r.id);
      let reason: string | null = null;
      if (!roleAllowed) {
        reason = `Not permitted for role "${actorRole.label}"`;
      } else if (totalCount > 0 && visibleCount === 0) {
        reason = `Not permitted for scope "${actorRole.scope}" (${actor.team || actor.name})`;
      } else if (totalCount === 0) {
        reason = "No user records assigned to this role yet";
      }
      return {
        roleId: r.id,
        roleLabel: r.label,
        roleGroup: r.group,
        roleTier: r.tier,
        roleTone: r.tone,
        totalCount,
        visibleCount,
        hiddenCount,
        visible: roleAllowed && (totalCount === 0 || visibleCount > 0),
        reason,
      };
    });

  return {
    actorRole,
    totalUsersInSource: allUsers.length,
    visibleUsers,
    hiddenUsersCount: allUsers.length - visibleUsers.length,
    hiddenRoles,
    roleCoverage,
    definedRoles: resolveAllRoles(policy),
  };
}
