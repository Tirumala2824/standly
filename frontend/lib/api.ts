import * as React from "react";

// The one fetch helper module.
// Server components call the backend API directly with the incoming session cookie forwarded.
// Client components use relative /api paths (proxied to the backend at runtime by app/api/[...path]/route.ts) with credentials.
// No API key or secret ever reaches the browser: credentials live only in the backend.
const SSR_TIMEOUT_MS = 10_000;
const CLIENT_TIMEOUT_MS = 15_000;

function getApiUrl(): string {
  return (process.env.STANDLY_API_URL ?? "http://localhost:8000").replace(/\/+$/, "");
}

export class ApiError extends Error {
  constructor(public status: number, message: string) {
    super(message);
  }
}

export function readCsrfToken(): string | null {
  if (typeof document === "undefined") return null;
  for (const part of document.cookie.split(";")) {
    const [k, ...rest] = part.trim().split("=");
    if (k === "standly_csrf") {
      return decodeURIComponent(rest.join("="));
    }
  }
  return null;
}

async function fetchJSON(path: string, cookieHeader?: string): Promise<unknown> {
  const headers: Record<string, string> = {};
  if (cookieHeader) headers.cookie = cookieHeader;
  const res = await fetch(`${getApiUrl()}${path}`, {
    cache: "no-store",
    headers,
    signal: AbortSignal.timeout(SSR_TIMEOUT_MS),
  });
  if (!res.ok) throw new ApiError(res.status, `GET ${path} failed: ${res.status}`);
  return res.json();
}

const cachedFetchJSON =
  typeof React.cache === "function" ? React.cache(fetchJSON) : fetchJSON;

export async function getJSON<T>(path: string, cookieHeader?: string): Promise<T> {
  return (await cachedFetchJSON(path, cookieHeader)) as T;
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
type TextResult = { ok: boolean; status: number; text: string; detail?: string };
export type SendOptions = { signal?: AbortSignal };

function createAbortError(reason?: unknown): Error {
  if (reason instanceof Error && reason.name === "AbortError") return reason;
  if (typeof DOMException !== "undefined") {
    return new DOMException("The operation was aborted.", "AbortError");
  }
  const err = new Error("The operation was aborted.");
  err.name = "AbortError";
  return err;
}

function buildRequestSignal(timeoutMs: number, signal?: AbortSignal): AbortSignal {
  const timeoutSignal = AbortSignal.timeout(timeoutMs);
  if (!signal) return timeoutSignal;
  if (typeof AbortSignal.any === "function") {
    return AbortSignal.any([signal, timeoutSignal]);
  }
  return signal;
}

export async function clientGetJSON<T>(path: string, options?: SendOptions): Promise<SendResult<T>> {
  if (options?.signal?.aborted) {
    throw createAbortError(options.signal.reason);
  }
  try {
    const res = await fetch(`/api${path.replace(/^\/api/, "")}`, {
      method: "GET",
      credentials: "include",
      cache: "no-store",
      signal: buildRequestSignal(CLIENT_TIMEOUT_MS, options?.signal),
    });
    const data = await res.json().catch(() => ({}));
    if (options?.signal?.aborted) {
      throw createAbortError(options.signal.reason);
    }
    return { ok: res.ok, status: res.status, data };
  } catch (err) {
    if (options?.signal?.aborted) {
      throw createAbortError(err);
    }
    const isTimeout =
      err instanceof Error && (err.name === "TimeoutError" || err.name === "AbortError");
    return {
      ok: false,
      status: isTimeout ? 408 : 0,
      data: {
        detail: isTimeout
          ? "Request timed out. Please try again."
          : "Could not reach the server. Check your connection and try again.",
      },
    };
  }
}

export async function clientGetText(path: string, options?: SendOptions): Promise<TextResult> {
  if (options?.signal?.aborted) {
    throw createAbortError(options.signal.reason);
  }
  try {
    const res = await fetch(`/api${path.replace(/^\/api/, "")}`, {
      method: "GET",
      credentials: "include",
      cache: "no-store",
      signal: buildRequestSignal(CLIENT_TIMEOUT_MS, options?.signal),
    });
    const text = await res.text();
    if (options?.signal?.aborted) {
      throw createAbortError(options.signal.reason);
    }
    if (!res.ok) {
      let detail = `Request failed (${res.status})`;
      try {
        const parsed = JSON.parse(text) as unknown;
        detail = errorText(parsed, detail);
      } catch {
        if (text.trim()) detail = text.trim();
      }
      return { ok: false, status: res.status, text: "", detail };
    }
    return { ok: true, status: res.status, text };
  } catch (err) {
    if (options?.signal?.aborted) {
      throw createAbortError(err);
    }
    const isTimeout =
      err instanceof Error && (err.name === "TimeoutError" || err.name === "AbortError");
    return {
      ok: false,
      status: isTimeout ? 408 : 0,
      text: "",
      detail: isTimeout
        ? "Request timed out. Please try again."
        : "Could not reach the server. Check your connection and try again.",
    };
  }
}

async function send<T>(
  method: "POST" | "PATCH" | "DELETE",
  path: string,
  body?: unknown,
  options?: SendOptions
): Promise<SendResult<T>> {
  if (options?.signal?.aborted) {
    throw createAbortError(options.signal.reason);
  }
  const headers: Record<string, string> = { "Content-Type": "application/json" };
  const csrf = readCsrfToken();
  if (csrf) headers["X-CSRF-Token"] = csrf;
  try {
    const res = await fetch(`/api${path.replace(/^\/api/, "")}`, {
      method,
      credentials: "include",
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: buildRequestSignal(CLIENT_TIMEOUT_MS, options?.signal),
    });
    const data = await res.json().catch(() => ({}));
    if (options?.signal?.aborted) {
      throw createAbortError(options.signal.reason);
    }
    return { ok: res.ok, status: res.status, data };
  } catch (err) {
    if (options?.signal?.aborted) {
      throw createAbortError(err);
    }
    const isTimeout =
      err instanceof Error && (err.name === "TimeoutError" || err.name === "AbortError");
    return {
      ok: false,
      status: isTimeout ? 408 : 0,
      data: {
        detail: isTimeout
          ? "Request timed out. Please try again."
          : "Could not reach the server. Check your connection and try again.",
      },
    };
  }
}

export function postJSON<T>(path: string, body?: unknown, options?: SendOptions): Promise<SendResult<T>> {
  return send<T>("POST", path, body, options);
}

export function patchJSON<T>(path: string, body: unknown): Promise<SendResult<T>> {
  return send<T>("PATCH", path, body);
}

export function deleteJSON<T>(path: string): Promise<SendResult<T>> {
  return send<T>("DELETE", path);
}

export function errorText(data: unknown, fallback: string): string {
  const payload = data as { detail?: unknown; errors?: Array<{ path?: string; message?: string }> };
  const detail = payload?.detail;
  if (typeof detail === "string" && detail.trim()) return detail;
  if (Array.isArray(detail) && detail[0]?.msg) return String(detail[0].msg);
  if (Array.isArray(payload?.errors)) {
    const first = payload.errors[0];
    if (first?.message) {
      return first.path && first.path !== "$" ? `${first.path}: ${first.message}` : first.message;
    }
  }
  return fallback;
}

export function todayIST(): string {
  return new Date().toLocaleDateString("en-CA", { timeZone: "Asia/Kolkata" });
}
