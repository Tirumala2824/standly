import crypto from "node:crypto";
import { NextResponse } from "next/server";
import { createSessionToken, SESSION_COOKIE } from "@/lib/auth";
import { loadPolicy, resolveRole, verifySecret } from "@/lib/rbac";

function safeEq(a: string, b: string): boolean {
  const ba = Buffer.from(a);
  const bb = Buffer.from(b);
  if (ba.length !== bb.length) return false;
  return crypto.timingSafeEqual(ba, bb);
}

export async function POST(req: Request) {
  let body: { email?: string; passcode?: string } = {};
  try {
    body = (await req.json()) as { email?: string; passcode?: string };
  } catch {
    return NextResponse.json({ detail: "Invalid JSON body" }, { status: 400 });
  }

  const email = (body.email ?? "").trim().toLowerCase();
  const passcode = (body.passcode ?? "").trim();
  if (!email || !passcode) {
    return NextResponse.json({ detail: "Email and passcode are required" }, { status: 400 });
  }

  const policy = loadPolicy();
  const account = policy.accounts.find((a) => a.email.toLowerCase() === email);
  if (!account) {
    return NextResponse.json({ detail: "Invalid credentials" }, { status: 401 });
  }

  const ok = account.passcodeHash
    ? verifySecret(passcode, account.passcodeHash)
    : account.passcode
    ? safeEq(passcode, account.passcode)
    : false;

  if (!ok) {
    return NextResponse.json({ detail: "Invalid credentials" }, { status: 401 });
  }

  const role = resolveRole(policy, account.roleId);
  if (!role) {
    return NextResponse.json({ detail: `Role "${account.roleId}" missing from policy` }, { status: 500 });
  }

  const token = createSessionToken({
    accountId: account.id,
    email: account.email,
    name: account.name,
    title: account.title,
    team: account.team,
    roleId: role.id,
  });

  const res = NextResponse.json({
    user: {
      accountId: account.id,
      email: account.email,
      name: account.name,
      title: account.title,
      team: account.team,
      roleId: role.id,
      roleLabel: role.label,
      roleGroup: role.group,
      permissions: role.effectivePermissions,
      visibleRoleIds: role.effectiveVisibleRoleIds,
    },
  });

  const isHttps =
    req.headers.get("x-forwarded-proto") === "https" || req.url.startsWith("https://");

  res.cookies.set(SESSION_COOKIE, token, {
    httpOnly: true,
    sameSite: "lax",
    path: "/",
    maxAge: 60 * 60 * 12,
    secure: isHttps,
  });
  return res;
}
