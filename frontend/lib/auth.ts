import crypto from "node:crypto";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { loadPolicy, resolveRole, type ResolvedRole } from "./rbac";

export const SESSION_COOKIE = "standly_session";

const SECRET = process.env.STANDLY_SESSION_SECRET ?? "standly-dev-hmac-key-change-in-prod";

export type SessionPayload = {
  accountId: string;
  email: string;
  name: string;
  title: string;
  team: string;
  roleId: string;
  iat: number;
  exp: number;
};

export type ActiveSession = SessionPayload & {
  role: ResolvedRole;
};

function sign(data: string): string {
  return crypto.createHmac("sha256", SECRET).update(data).digest("base64url");
}

export function createSessionToken(payload: Omit<SessionPayload, "iat" | "exp">): string {
  const now = Math.floor(Date.now() / 1000);
  const full: SessionPayload = {
    ...payload,
    iat: now,
    exp: now + 60 * 60 * 12,
  };
  const encoded = Buffer.from(JSON.stringify(full), "utf-8").toString("base64url");
  const sig = sign(encoded);
  return `${encoded}.${sig}`;
}

export function verifySessionToken(token: string | undefined): SessionPayload | null {
  if (!token) return null;
  const dot = token.lastIndexOf(".");
  if (dot <= 0) return null;
  const encoded = token.slice(0, dot);
  const sig = token.slice(dot + 1);
  const expected = sign(encoded);
  const a = Buffer.from(sig);
  const b = Buffer.from(expected);
  if (a.length !== b.length || !crypto.timingSafeEqual(a, b)) return null;
  try {
    const parsed = JSON.parse(Buffer.from(encoded, "base64url").toString("utf-8")) as SessionPayload;
    if (!parsed.exp || parsed.exp < Math.floor(Date.now() / 1000)) return null;
    return parsed;
  } catch {
    return null;
  }
}

export function getSessionFromCookies(): ActiveSession | null {
  const token = cookies().get(SESSION_COOKIE)?.value;
  const payload = verifySessionToken(token);
  if (!payload) return null;
  const policy = loadPolicy();
  const role = resolveRole(policy, payload.roleId);
  if (!role) return null;
  return { ...payload, role };
}

export function requireSession(nextPath = "/"): ActiveSession {
  const session = getSessionFromCookies();
  if (!session) {
    redirect(`/login?next=${encodeURIComponent(nextPath)}`);
  }
  return session;
}

export function getSessionFromRequest(req: Request): ActiveSession | null {
  const cookieHeader = req.headers.get("cookie") ?? "";
  const match = cookieHeader
    .split(";")
    .map((p) => p.trim())
    .find((p) => p.startsWith(`${SESSION_COOKIE}=`));
  if (!match) return null;
  const token = decodeURIComponent(match.slice(SESSION_COOKIE.length + 1));
  const payload = verifySessionToken(token);
  if (!payload) return null;
  const policy = loadPolicy();
  const role = resolveRole(policy, payload.roleId);
  if (!role) return null;
  return { ...payload, role };
}
