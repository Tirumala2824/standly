import { redirect } from "next/navigation";
import LoginForm from "@/components/LoginForm";
import { getJSON } from "@/lib/api";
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
  }[];
  roles: ResolvedRole[];
  permissions: PermissionDef[];
};

export default async function LoginPage({ searchParams }: { searchParams: { next?: string } }) {
  const existing = await getSessionFromBackend();
  if (existing) {
    redirect(searchParams.next?.startsWith("/") ? searchParams.next : "/");
  }

  const data = await getJSON<AccountsPayload>("/api/auth/accounts");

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
      nextPath={searchParams.next ?? "/"}
    />
  );
}
