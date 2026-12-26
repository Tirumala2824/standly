export const DEFAULT_PROXY_TIMEOUT_MS = 30_000;
export const DEFAULT_PROXY_MAX_BODY_BYTES = 2 * 1024 * 1024; // 2 MiB

const HOP_BY_HOP_REQUEST_HEADERS = new Set([
  "connection",
  "keep-alive",
  "proxy-authenticate",
  "proxy-authorization",
  "te",
  "trailers",
  "transfer-encoding",
  "upgrade",
  "host",
  "content-length",
]);

const HOP_BY_HOP_RESPONSE_HEADERS = new Set([
  "connection",
  "keep-alive",
  "proxy-authenticate",
  "proxy-authorization",
  "te",
  "trailers",
  "transfer-encoding",
  "upgrade",
  "content-encoding",
  "content-length",
]);

const CONTROL_OR_SEP_RE = /[\x00-\x1f\x7f/\\]/;
const RAW_TRAVERSAL_RE = /(?:^|\/)\.\.?(?:\/|$)|%2e|%2f|%5c|%00|\\|\0/i;

function parsePositiveIntEnv(raw: string | undefined, fallback: number): number {
  if (!raw) return fallback;
  const parsed = Number.parseInt(raw.trim(), 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

export function getUpstreamBase(): string {
  return (process.env.STANDLY_API_URL || "http://localhost:8000").replace(/\/+$/, "");
}

export function getProxyTimeoutMs(): number {
  return parsePositiveIntEnv(process.env.STANDLY_PROXY_TIMEOUT_MS, DEFAULT_PROXY_TIMEOUT_MS);
}

export function getProxyMaxBodyBytes(): number {
  return parsePositiveIntEnv(
    process.env.STANDLY_PROXY_MAX_BODY_BYTES,
    DEFAULT_PROXY_MAX_BODY_BYTES
  );
}

/**
 * Validates path segments against traversal (., ..), null bytes, backslashes,
 * control characters, and single/multi-encoded variants.
 */
export function validateProxyPath(pathSegments: string[], rawPathname?: string): boolean {
  if (!Array.isArray(pathSegments) || pathSegments.length === 0) {
    return false;
  }

  if (rawPathname && RAW_TRAVERSAL_RE.test(rawPathname)) {
    return false;
  }

  for (const segment of pathSegments) {
    let current = segment;
    for (let round = 0; round < 3; round++) {
      if (
        current.length === 0 ||
        current === "." ||
        current === ".." ||
        CONTROL_OR_SEP_RE.test(current)
      ) {
        return false;
      }

      if (!current.includes("%")) {
        break;
      }

      try {
        const decoded = decodeURIComponent(current);
        if (decoded === current) {
          break;
        }
        current = decoded;
      } catch {
        // Malformed percent-encoding
        return false;
      }
    }

    if (
      current.length === 0 ||
      current === "." ||
      current === ".." ||
      CONTROL_OR_SEP_RE.test(current)
    ) {
      return false;
    }
  }

  return true;
}

export async function readBoundedBody(
  request: Request,
  maxBytes: number
): Promise<{ ok: true; body?: ArrayBuffer } | { ok: false; status: 413 }> {
  const contentLengthHeader = request.headers.get("content-length");
  if (contentLengthHeader !== null) {
    const declaredLength = Number.parseInt(contentLengthHeader.trim(), 10);
    if (Number.isFinite(declaredLength) && declaredLength > maxBytes) {
      return { ok: false, status: 413 };
    }
  }

  if (!request.body) {
    return { ok: true };
  }

  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let totalBytes = 0;

  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!value || value.byteLength === 0) continue;

      totalBytes += value.byteLength;
      if (totalBytes > maxBytes) {
        await reader.cancel().catch(() => {});
        return { ok: false, status: 413 };
      }
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }

  if (totalBytes === 0) {
    return { ok: true };
  }

  const combined = new Uint8Array(totalBytes);
  let offset = 0;
  for (const chunk of chunks) {
    combined.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return { ok: true, body: combined.buffer };
}

function buildUpstreamSignal(
  timeoutMs: number,
  clientSignal?: AbortSignal
): { signal: AbortSignal; isTimeout: () => boolean } {
  const timeoutSignal = AbortSignal.timeout(timeoutMs);
  if (!clientSignal) {
    return { signal: timeoutSignal, isTimeout: () => timeoutSignal.aborted };
  }
  if (typeof AbortSignal.any === "function") {
    return {
      signal: AbortSignal.any([clientSignal, timeoutSignal]),
      isTimeout: () => timeoutSignal.aborted,
    };
  }
  return { signal: timeoutSignal, isTimeout: () => timeoutSignal.aborted };
}

function jsonError(detail: string, status: number): Response {
  return new Response(JSON.stringify({ detail }), {
    status,
    headers: { "content-type": "application/json" },
  });
}

export interface ProxyOptions {
  fetchImpl?: typeof fetch;
  upstreamBase?: string;
  timeoutMs?: number;
  maxBodyBytes?: number;
  rawPathname?: string;
  search?: string;
}

export async function proxyApiRequest(
  request: Request,
  pathSegments: string[],
  options: ProxyOptions = {}
): Promise<Response> {
  const rawPathname = options.rawPathname ?? new URL(request.url).pathname;
  if (!validateProxyPath(pathSegments, rawPathname)) {
    return jsonError("Invalid request path", 400);
  }

  const upstreamBase = (options.upstreamBase ?? getUpstreamBase()).replace(/\/+$/, "");
  const timeoutMs = options.timeoutMs ?? getProxyTimeoutMs();
  const maxBodyBytes = options.maxBodyBytes ?? getProxyMaxBodyBytes();
  const fetchImpl = options.fetchImpl ?? fetch;
  const search = options.search ?? new URL(request.url).search;

  const forwardHeaders = new Headers();
  request.headers.forEach((value, key) => {
    if (!HOP_BY_HOP_REQUEST_HEADERS.has(key.toLowerCase())) {
      forwardHeaders.append(key, value);
    }
  });

  const { signal, isTimeout } = buildUpstreamSignal(timeoutMs, request.signal);
  const init: RequestInit = {
    method: request.method,
    headers: forwardHeaders,
    redirect: "manual",
    cache: "no-store",
    signal,
  };

  if (request.method !== "GET" && request.method !== "HEAD") {
    const bodyResult = await readBoundedBody(request, maxBodyBytes);
    if (!bodyResult.ok) {
      return jsonError("Request body too large", 413);
    }
    if (bodyResult.body && bodyResult.body.byteLength > 0) {
      init.body = bodyResult.body;
    }
  }

  const encodedPath = pathSegments.map((s) => encodeURIComponent(s)).join("/");
  const targetUrl = `${upstreamBase}/api/${encodedPath}${search}`;

  let upstreamRes: Response;
  try {
    upstreamRes = await fetchImpl(targetUrl, init);
  } catch (err) {
    const timedOut =
      isTimeout() ||
      (err instanceof Error && err.name === "TimeoutError");
    // Log sanitized diagnostics on server without leaking upstream URLs or err.message to clients.
    console.error(
      `[api-proxy] upstream ${timedOut ? "timeout" : "error"} method=${request.method} path=/api/${encodedPath}`
    );
    if (timedOut) {
      return jsonError("Upstream API request timed out", 504);
    }
    return jsonError("Upstream API unavailable", 502);
  }

  const responseHeaders = new Headers();
  upstreamRes.headers.forEach((value, key) => {
    const lower = key.toLowerCase();
    if (lower === "set-cookie" || HOP_BY_HOP_RESPONSE_HEADERS.has(lower)) {
      return;
    }
    responseHeaders.append(key, value);
  });

  const setCookies =
    typeof upstreamRes.headers.getSetCookie === "function"
      ? upstreamRes.headers.getSetCookie()
      : [];
  for (const cookie of setCookies) {
    responseHeaders.append("set-cookie", cookie);
  }

  const hasNoBody =
    upstreamRes.status === 204 ||
    upstreamRes.status === 304 ||
    request.method === "HEAD";

  return new Response(hasNoBody ? null : upstreamRes.body, {
    status: upstreamRes.status,
    statusText: upstreamRes.statusText,
    headers: responseHeaders,
  });
}
