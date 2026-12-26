import { cache } from "react";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";

const AUTH_TIMEOUT_MS = 10_000;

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

export class BackendUnavailableError extends Error {
  status?: number;
  constructor(message: string, status?: number) {
    super(message);
    this.name = "BackendUnavailableError";
    this.status = status;
  }
}

export const getSessionFromBackend = cache(async (): Promise<SessionUser | null> => {
  const cookieHeader = await getCookieHeader();
  if (!cookieHeader) return null;
  let res: Response;
  try {
    res = await fetch(`${getApiUrl()}/api/auth/me`, {
      cache: "no-store",
      headers: { cookie: cookieHeader },
      signal: AbortSignal.timeout(AUTH_TIMEOUT_MS),
    });
  } catch (err) {
    const isTimeout =
      err instanceof Error && (err.name === "TimeoutError" || err.name === "AbortError");
    throw new BackendUnavailableError(
      isTimeout
        ? "Timed out reaching Standly backend during session check"
        : "Unable to reach Standly backend during session check"
    );
  }
  if (res.status === 401 || res.status === 403) {
    return null;
  }
  if (!res.ok) {
    throw new BackendUnavailableError(
      `Standly backend returned ${res.status} during session check`,
      res.status
    );
  }
  return (await res.json()) as SessionUser;
});

export async function requireSession(nextPath = "/"): Promise<{ session: SessionUser; cookieHeader: string }> {
  const session = await getSessionFromBackend();
  if (!session) {
    redirect(`/login?next=${encodeURIComponent(nextPath)}`);
  }
  return { session, cookieHeader: await getCookieHeader() };
}
