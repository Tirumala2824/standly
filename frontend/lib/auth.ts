import { cache } from "react";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import {
  getLocalDeskPersona,
  listLocalDeskPersonas,
  type LocalDeskPersona,
} from "@/lib/data";

export { getLocalDeskPersona, listLocalDeskPersonas, type LocalDeskPersona };

const AUTH_TIMEOUT_MS = 10_000;
const SESSION_COOKIE = "standly_session";

function getApiUrl(): string {
  return (process.env.STANDLY_API_URL ?? "http://localhost:8000").replace(/\/+$/, "");
}

export type SessionUser = {
  accountId: string;
  email: string;
  name: string;
  title: string;
  team: string;
  roleId: string;
  roleLabel: string;
  roleGroup: string;
  roleTone: string;
  scope: "all" | "team" | "self";
  permissions: string[];
  visibleRoleIds: string[];
};

export async function getCookieHeader(): Promise<string> {
  const cookieStore = await cookies();
  return cookieStore
    .getAll()
    .map((c) => `${c.name}=${c.value}`)
    .join("; ");
}

export const getSessionFromBackend = cache(async (): Promise<SessionUser | null> => {
  const cookieStore = await cookies();
  if (!cookieStore.get(SESSION_COOKIE)?.value) return null;
  const cookieHeader = cookieStore
    .getAll()
    .map((c) => `${c.name}=${c.value}`)
    .join("; ");
  if (!cookieHeader) return null;
  try {
    const res = await fetch(`${getApiUrl()}/api/auth/me`, {
      cache: "no-store",
      headers: { cookie: cookieHeader },
      signal: AbortSignal.timeout(AUTH_TIMEOUT_MS),
    });
    if (!res.ok) return null;
    return (await res.json()) as SessionUser;
  } catch {
    return null;
  }
});

export async function requireSession(nextPath = "/"): Promise<{ session: SessionUser; cookieHeader: string }> {
  const session = await getSessionFromBackend();
  if (!session) {
    redirect(`/login?next=${encodeURIComponent(nextPath)}`);
  }
  return { session, cookieHeader: await getCookieHeader() };
}
