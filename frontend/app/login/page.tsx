import type { Metadata } from "next";
import { redirect } from "next/navigation";
import LoginForm from "@/components/LoginForm";
import { getJSONOr } from "@/lib/api";
import { getSessionFromBackend } from "@/lib/auth";
import { sanitizeRedirectPath } from "@/lib/redirect";
import type { PermissionDef, ResolvedRole } from "@/lib/rbac";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Sign In",
};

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

export default async function LoginPage({ searchParams }: { searchParams: Promise<{ next?: string | string[] }> }) {
  const sp = await searchParams;
  const safeNext = sanitizeRedirectPath(sp.next);
  let existing = null;
  try {
    existing = await getSessionFromBackend();
  } catch {
    // Allow login page to render even if backend is temporarily unreachable.
  }
  if (existing) {
    redirect(safeNext);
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
      nextPath={safeNext}
    />
  );
}
