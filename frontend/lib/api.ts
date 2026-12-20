// Server-side fetches go straight to FastAPI with the incoming session cookie forwarded.
// Client components use relative /api paths (rewritten to FastAPI) with credentials included.
const API = process.env.STANDLY_API_URL ?? "http://localhost:8000";

export async function getJSON<T>(path: string, cookieHeader?: string): Promise<T> {
  const headers: Record<string, string> = {};
  if (cookieHeader) headers.cookie = cookieHeader;
  const res = await fetch(`${API}${path}`, { cache: "no-store", headers });
  if (!res.ok) throw new Error(`GET ${path} failed: ${res.status}`);
  return (await res.json()) as T;
}

export async function postJSON<T>(
  path: string,
  body?: unknown
): Promise<{ ok: boolean; status: number; data: T | { detail: string } }> {
  const res = await fetch(`/api${path.replace(/^\/api/, "")}`, {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  return { ok: res.ok, status: res.status, data };
}

export function todayIST(): string {
  return new Date().toLocaleDateString("en-CA", { timeZone: "Asia/Kolkata" });
}
