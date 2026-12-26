import type { Metadata } from "next";
import AccessRestricted from "@/components/AccessRestricted";
import AccountManager from "@/components/AccountManager";
import SessionManager from "@/components/SessionManager";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type ResolvedRole } from "@/lib/rbac";
import type { AccountView, SessionView } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Accounts",
};

export default async function AccountsPage() {
  const { session, cookieHeader } = await requireSession("/accounts");
  const canManage =
    hasPermission(session.permissions, "accounts:manage") ||
    hasPermission(session.permissions, "roles:manage");

  if (!canManage) {
    return (
      <AccessRestricted
        roleLabel={session.roleLabel}
        missingPermission="accounts:manage"
        resource="Account & Session Management"
      />
    );
  }

  const [acctRes, roleRes, sessRes] = await Promise.all([
    getJSON<{ accounts: AccountView[] }>("/api/accounts", cookieHeader),
    getJSON<{ roles: ResolvedRole[] }>("/api/rbac/roles", cookieHeader),
    getJSONOr<{ sessions: SessionView[] }>("/api/auth/sessions", cookieHeader, { sessions: [] }),
  ]);

  const activeCount = acctRes.accounts.filter((a) => a.active).length;

  const canManageTeam = hasPermission(session.permissions, "team:manage");

  return (
    <div className="stack-lg">
      <header className="hero-panel">
        <div className="page-meta">
          <span>
            <span className="mono">{activeCount}</span> active accounts
          </span>
          <span>
            <span className="mono">{roleRes.roles.length}</span> roles
          </span>
          <span>
            <span className="mono">{sessRes.sessions.length}</span> active sessions
          </span>
        </div>
        <h1>Accounts & sessions</h1>
        <p>
          Create, update, deactivate, and reset passcodes for organization accounts. Deactivating an account or
          resetting its passcode immediately revokes all active server-side sessions.
        </p>
      </header>

      <AccountManager
        accounts={acctRes.accounts}
        roles={roleRes.roles}
        currentUserId={session.accountId}
        canManageTeam={canManageTeam}
      />

      <SessionManager sessions={sessRes.sessions} />
    </div>
  );
}
