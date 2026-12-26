// Pure TypeScript types matching FastAPI /api/rbac/* and /api/auth/* responses.
// No runtime policy evaluation lives in the frontend — FastAPI is the single source of truth.

export type PermissionDef = {
  key: string;
  label: string;
};

export type ResolvedRole = {
  id: string;
  label: string;
  group: string;
  tier: number;
  inherits: string[];
  scope: "all" | "team" | "self";
  visibleRoleIds: string[];
  tone: string;
  permissions: string[];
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
  accountId?: string;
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

export type DirectoryResponse = {
  actor: {
    name: string;
    email: string;
    team: string;
    roleId: string;
    roleLabel: string;
    roleTone: string;
    scope: "all" | "team" | "self";
    permissions: string[];
    visibleRoleIds: string[];
  };
  totalUsersInSource: number;
  visibleUsers: DirectoryUser[];
  hiddenUsersCount: number;
  hiddenRoles: HiddenRoleReport[];
  roleCoverage: RoleCoverageItem[];
};

export type VoiceStatus = {
  provider: string;
  mode: "live" | "dry_run" | "simulated";
  configured: boolean;
  baseUrl: string;
  callingWindowDefault: string;
  canInitiateCalls: boolean;
  canUseVoice: boolean;
};

export function hasPermission(permissions: string[] | undefined, permission: string): boolean {
  return Boolean(permissions?.includes(permission));
}
