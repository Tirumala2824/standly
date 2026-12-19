"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";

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
        setError(data.detail ?? "Sign-in failed");
        return;
      }
      router.push(nextPath.startsWith("/") ? nextPath : "/");
      router.refresh();
    } catch {
      setError("Unable to reach authentication service");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="hero-grid" style={{ marginTop: 12 }}>
      <section className="verdict-card">
        <div className="context-tags">
          <span className="sticker lime">{roles.length} roles defined</span>
          <span className="sticker">{accounts.length} accounts</span>
        </div>

        <h1 className="verdict-headline">
          Sign in to open your <span className="verdict-highlight">role-scoped</span> workspace.
        </h1>

        <form
          className="stack-lg"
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
            <div className="sticker coral" role="alert" style={{ width: "fit-content" }}>
              {error}
            </div>
          ) : null}

          <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
            <button type="submit" className="ptt-btn" disabled={busy}>
              {busy ? "Verifying…" : "Sign in"}
            </button>
          </div>
        </form>
      </section>

      <aside className="panel" aria-label="Accounts from policy store">
        <h2>Accounts by role</h2>
        <p style={{ margin: "0 0 12px", fontSize: 13.5, color: "var(--muted)" }}>
          Select any account loaded from the live role policy to fill its email.
        </p>
        <div className="evidence-list">
          {accounts.map((acc) => {
            const active = email.toLowerCase() === acc.email.toLowerCase();
            return (
              <button
                key={acc.id}
                type="button"
                className={`evidence-card${active ? " active-acc" : ""}`}
                onClick={() => {
                  setEmail(acc.email);
                  setError(null);
                }}
                style={{
                  textAlign: "left",
                  cursor: "pointer",
                  background: active ? "var(--lime)" : "var(--bg)",
                  boxShadow: active ? "var(--shadow-sm)" : "none",
                }}
              >
                <div className="context-tags" style={{ justifyContent: "space-between", width: "100%" }}>
                  <strong>{acc.name}</strong>
                  <span className="sticker" style={{ background: acc.roleTone }}>
                    {acc.roleLabel}
                  </span>
                </div>
                <span className="mono" style={{ fontSize: 11.5, color: "var(--ink-2)" }}>
                  {acc.email}
                </span>
                <span style={{ fontSize: 12.5, color: "var(--muted)" }}>
                  {acc.title.includes(acc.team) ? acc.title : `${acc.title} · ${acc.team}`}
                </span>
              </button>
            );
          })}
        </div>
      </aside>
    </div>
  );
}
