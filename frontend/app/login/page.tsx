import { redirect } from "next/navigation";
import LoginForm from "@/components/LoginForm";
import { getJSONOr } from "@/lib/api";
import { getSessionFromBackend } from "@/lib/auth";
import type { PermissionDef, ResolvedRole } from "@/lib/rbac";

export const dynamic = "force-dynamic";

type AccountsPayload = {
  accounts: {
    id: string;
    name: string;
    email: string;
    title: string;
    team: string;
    roleId: string;
    roleLabel: string;
    roleGroup: string;
    roleTone: string;
    demoPasscode?: string | null;
  }[];
  roles: ResolvedRole[];
  permissions: PermissionDef[];
};

export default async function LoginPage({ searchParams }: { searchParams: Promise<{ next?: string }> }) {
  const sp = await searchParams;
  const existing = await getSessionFromBackend();
  if (existing) {
    redirect(sp.next?.startsWith("/") ? sp.next : "/");
  }

  // The account picker exists only in demo mode; elsewhere the backend returns 404 and a plain form is shown.
  const data = await getJSONOr<AccountsPayload>("/api/auth/accounts", "", { accounts: [], roles: [], permissions: [] });

  return (
    <LoginForm
      accounts={data.accounts}
      roles={data.roles.map((r) => ({
        id: r.id,
        label: r.label,
        group: r.group,
        tier: r.tier,
        tone: r.tone,
        scope: r.scope,
        effectivePermissions: r.effectivePermissions,
      }))}
      nextPath={sp.next ?? "/"}
    />
  );
}
