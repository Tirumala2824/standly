"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { sanitizeRedirectPath } from "@/lib/redirect";
import { RoleTag } from "./Tags";

type AccountOption = {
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
};

type RoleOption = {
  id: string;
  label: string;
  group: string;
  tier: number;
  tone: string;
  scope: string;
  effectivePermissions: string[];
};

export default function LoginForm({
  accounts,
  roles,
  nextPath,
}: {
  accounts: AccountOption[];
  roles: RoleOption[];
  nextPath: string;
}) {
  const router = useRouter();
  const [email, setEmail] = useState(accounts[0]?.email ?? "");
  const [passcode, setPasscode] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(targetEmail: string, targetPasscode: string) {
    setError(null);
    setBusy(true);
    try {
      const res = await fetch("/api/auth/login", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ email: targetEmail, passcode: targetPasscode }),
      });
      const data = (await res.json().catch(() => ({}))) as { detail?: string };
      if (!res.ok) {
        setError(data.detail ?? "Sign in failed");
        return;
      }
      router.push(sanitizeRedirectPath(nextPath));
      router.refresh();
    } catch {
      setError("Could not reach the sign-in service");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="login-grid">
      <section className="verdict-card">
        <div className="verdict-text">
          <h1 className="verdict-headline">
            Sign in to your team&apos;s <span className="hl">standup brief</span>
          </h1>
          <p className="verdict-facts">
            {accounts.length > 0
              ? `Demo mode: ${accounts.length} synthetic accounts across ${roles.length} roles. What you see depends on the role you sign in as.`
              : "Sign in with the account your administrator gave you."}
          </p>
        </div>

        <form
          className="stack-md"
          onSubmit={(ev) => {
            ev.preventDefault();
            void submit(email, passcode);
          }}
        >
          <label className="field-label">
            Email
            <input
              type="email"
              required
              value={email}
              onChange={(ev) => setEmail(ev.target.value)}
              autoComplete="username"
            />
          </label>
          <label className="field-label">
            Passcode
            <input
              type="password"
              required
              value={passcode}
              onChange={(ev) => setPasscode(ev.target.value)}
              autoComplete="current-password"
            />
          </label>

          {error ? (
            <div className="msg err" role="alert">
              {error}
            </div>
          ) : null}

          <div className="form-actions">
            <button type="submit" className="btn-ink" disabled={busy}>
              {busy ? "Checking…" : "Sign in"}
            </button>
          </div>
        </form>
      </section>

      {accounts.length > 0 ? (
      <aside className="panel" aria-label="Demo accounts">
        <h2>
          Accounts by role <span className="mono">{accounts.length}</span>
        </h2>
        <p className="panel-note">Pick one to fill in its email and published demo passcode</p>
        <div className="account-list">
          {accounts.map((acc) => {
            const active = email.toLowerCase() === acc.email.toLowerCase();
            return (
              <button
                key={acc.id}
                type="button"
                className="account-row"
                aria-pressed={active}
                onClick={() => {
                  setEmail(acc.email);
                  if (acc.demoPasscode) setPasscode(acc.demoPasscode);
                  setError(null);
                }}
              >
                <span className="account-name">{acc.name}</span>
                <RoleTag label={acc.roleLabel} tone={acc.roleTone} />
                <span className="account-sub">
                  <span className="mono">{acc.email}</span>
                  {" · "}
                  {acc.title.includes(acc.team) ? acc.title : `${acc.title} · ${acc.team}`}
                </span>
              </button>
            );
          })}
        </div>
      </aside>
      ) : null}
    </div>
  );
}
