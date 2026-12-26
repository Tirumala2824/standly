"use client";

import { useRouter } from "next/navigation";
import { useId, useState } from "react";
import { errorText, postJSON } from "@/lib/api";
import { sanitizeRedirectPath } from "@/lib/redirect";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";
import { RoleTag } from "./Tags";

type LoginField = "email" | "passcode";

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
  const statusId = useId();
  const [email, setEmail] = useState(accounts[0]?.email ?? "");
  const [passcode, setPasscode] = useState("");
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);
  const [invalidFields, setInvalidFields] = useState<Set<LoginField>>(() => new Set());
  const [busy, setBusy] = useState(false);

  function clearFieldError(field: LoginField) {
    setInvalidFields((prev) => {
      if (!prev.has(field)) return prev;
      const next = new Set(prev);
      next.delete(field);
      return next;
    });
  }

  async function submit(targetEmail: string, targetPasscode: string) {
    setMsg(null);
    setInvalidFields(new Set());
    setBusy(true);
    try {
      const res = await postJSON("/api/auth/login", {
        email: targetEmail,
        passcode: targetPasscode,
      });
      if (!res.ok) {
        setInvalidFields(new Set(["email", "passcode"]));
        setMsg({ kind: "err", text: errorText(res.data, "Sign in failed") });
        return;
      }
      router.push(sanitizeRedirectPath(nextPath));
      router.refresh();
    } catch {
      setInvalidFields(new Set(["email", "passcode"]));
      setMsg({ kind: "err", text: "Could not reach the sign-in service" });
    } finally {
      setBusy(false);
    }
  }

  const fieldErrorProps = (field: LoginField) =>
    invalidFields.has(field)
      ? { "aria-invalid": true as const, "aria-describedby": statusId }
      : {};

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
              onChange={(ev) => {
                setEmail(ev.target.value);
                clearFieldError("email");
              }}
              autoComplete="username"
              {...fieldErrorProps("email")}
            />
          </label>
          <label className="field-label">
            Passcode
            <input
              type="password"
              required
              value={passcode}
              onChange={(ev) => {
                setPasscode(ev.target.value);
                clearFieldError("passcode");
              }}
              autoComplete="current-password"
              {...fieldErrorProps("passcode")}
            />
          </label>

          <StatusMessage id={statusId} message={msg} />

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
                  setMsg(null);
                  setInvalidFields(new Set());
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
