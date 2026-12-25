// The one fetch helper module.
// Server components call FastAPI directly with the incoming session cookie forwarded.
// Client components use relative /api paths (proxied to FastAPI at runtime by app/api/[...path]/route.ts) with credentials.
// No API key or secret ever reaches the browser: Bolna credentials live only in the backend.
function getApiUrl(): string {
  return (process.env.STANDLY_API_URL ?? "http://localhost:8000").replace(/\/+$/, "");
}

export class ApiError extends Error {
  constructor(public status: number, message: string) {
    super(message);
  }
}

export async function getJSON<T>(path: string, cookieHeader?: string): Promise<T> {
  const headers: Record<string, string> = {};
  if (cookieHeader) headers.cookie = cookieHeader;
  const res = await fetch(`${getApiUrl()}${path}`, { cache: "no-store", headers });
  if (!res.ok) throw new ApiError(res.status, `GET ${path} failed: ${res.status}`);
  return (await res.json()) as T;
}

/** Like getJSON but resolves to `fallback` on any failure, for optional dashboard panels. */
export async function getJSONOr<T>(path: string, cookieHeader: string, fallback: T): Promise<T> {
  try {
    return await getJSON<T>(path, cookieHeader);
  } catch {
    return fallback;
  }
}

type SendResult<T> = { ok: boolean; status: number; data: T | { detail: string } };

async function send<T>(method: "POST" | "PATCH", path: string, body?: unknown): Promise<SendResult<T>> {
  const res = await fetch(`/api${path.replace(/^\/api/, "")}`, {
    method,
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  return { ok: res.ok, status: res.status, data };
}

export function postJSON<T>(path: string, body?: unknown): Promise<SendResult<T>> {
  return send<T>("POST", path, body);
}

export function patchJSON<T>(path: string, body: unknown): Promise<SendResult<T>> {
  return send<T>("PATCH", path, body);
}

export function errorText(data: unknown, fallback: string): string {
  const detail = (data as { detail?: unknown })?.detail;
  if (typeof detail === "string") return detail;
  if (Array.isArray(detail) && detail[0]?.msg) return String(detail[0].msg);
  return fallback;
}

export function todayIST(): string {
  return new Date().toLocaleDateString("en-CA", { timeZone: "Asia/Kolkata" });
}
