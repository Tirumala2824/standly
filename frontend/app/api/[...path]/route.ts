import { NextRequest, NextResponse } from "next/server";

export const dynamic = "force-dynamic";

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

const DEFAULT_UPSTREAM_TIMEOUT_MS = 25_000;

function getUpstreamBase(): string {
  return (process.env.STANDLY_API_URL || "http://localhost:8000").replace(/\/+$/, "");
}

function getUpstreamTimeoutMs(): number {
  const raw = process.env.STANDLY_API_PROXY_TIMEOUT_MS;
  if (!raw) return DEFAULT_UPSTREAM_TIMEOUT_MS;
  const parsed = Number(raw);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : DEFAULT_UPSTREAM_TIMEOUT_MS;
}

async function proxy(
  request: NextRequest,
  context: { params: Promise<{ path: string[] }> }
): Promise<NextResponse> {
  const { path: pathSegments } = await context.params;
  const path = pathSegments.join("/");
  const targetUrl = `${getUpstreamBase()}/api/${path}${request.nextUrl.search}`;

  const forwardHeaders = new Headers();
  request.headers.forEach((value, key) => {
    if (!HOP_BY_HOP_REQUEST_HEADERS.has(key.toLowerCase())) {
      forwardHeaders.append(key, value);
    }
  });

  const existingRequestId = forwardHeaders.get("x-request-id")?.trim();
  const requestId =
    existingRequestId && existingRequestId.length <= 128 ? existingRequestId : crypto.randomUUID();
  forwardHeaders.set("x-request-id", requestId);

  const timeoutMs = getUpstreamTimeoutMs();
  const timeoutSignal = AbortSignal.timeout(timeoutMs);
  const signal =
    typeof AbortSignal.any === "function"
      ? AbortSignal.any([request.signal, timeoutSignal])
      : timeoutSignal;

  const init: RequestInit = {
    method: request.method,
    headers: forwardHeaders,
    redirect: "manual",
    cache: "no-store",
    signal,
  };

  if (request.method !== "GET" && request.method !== "HEAD") {
    const body = await request.arrayBuffer();
    if (body.byteLength > 0) {
      init.body = body;
    }
  }

  let upstreamRes: Response;
  try {
    upstreamRes = await fetch(targetUrl, init);
  } catch (err) {
    const isTimeout =
      timeoutSignal.aborted || (err instanceof Error && err.name === "TimeoutError");
    const status = isTimeout ? 504 : 502;
    const message = isTimeout
      ? `API proxy timeout after ${timeoutMs}ms`
      : `API proxy error: ${err instanceof Error ? err.message : "Upstream API unreachable"}`;
    console.error("[Standly API Proxy]", {
      request_id: requestId,
      method: request.method,
      path: `/api/${path}`,
      status,
      reason: isTimeout ? "timeout" : "upstream_unreachable",
    });
    return NextResponse.json(
      { detail: message },
      { status, headers: { "X-Request-Id": requestId } }
    );
  }

  const responseHeaders = new Headers();
  upstreamRes.headers.forEach((value, key) => {
    const lower = key.toLowerCase();
    if (lower === "set-cookie" || HOP_BY_HOP_RESPONSE_HEADERS.has(lower)) {
      return;
    }
    responseHeaders.append(key, value);
  });
  if (!responseHeaders.has("x-request-id")) {
    responseHeaders.set("x-request-id", requestId);
  }

  const setCookies =
    typeof upstreamRes.headers.getSetCookie === "function"
      ? upstreamRes.headers.getSetCookie()
      : [];
  for (const cookie of setCookies) {
    responseHeaders.append("set-cookie", cookie);
  }

  const hasNoBody = upstreamRes.status === 204 || upstreamRes.status === 304 || request.method === "HEAD";
  return new NextResponse(hasNoBody ? null : upstreamRes.body, {
    status: upstreamRes.status,
    statusText: upstreamRes.statusText,
    headers: responseHeaders,
  });
}

export const GET = proxy;
export const POST = proxy;
export const PUT = proxy;
export const PATCH = proxy;
export const DELETE = proxy;
export const HEAD = proxy;
export const OPTIONS = proxy;
