import LoginForm from "@/components/LoginForm";
import { getSessionFromCookies } from "@/lib/auth";
import { loadPolicy, resolveAllRoles } from "@/lib/rbac";
import { redirect } from "next/navigation";

export const dynamic = "force-dynamic";

export default function LoginPage({ searchParams }: { searchParams: { next?: string } }) {
  const existing = getSessionFromCookies();
  if (existing) {
    redirect(searchParams.next?.startsWith("/") ? searchParams.next : "/");
  }

  const policy = loadPolicy();
  const roles = resolveAllRoles(policy);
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

  return (
    <LoginForm
      accounts={accounts}
      roles={roles.map((r) => ({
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
