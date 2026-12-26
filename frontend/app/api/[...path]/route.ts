import { NextRequest } from "next/server";
import { proxyApiRequest } from "@/lib/api-proxy";

export const dynamic = "force-dynamic";

async function proxy(
  request: NextRequest,
  context: { params: Promise<{ path: string[] }> }
): Promise<Response> {
  const { path: pathSegments } = await context.params;
  return proxyApiRequest(request, pathSegments, {
    rawPathname: request.nextUrl.pathname,
    search: request.nextUrl.search,
  });
}

export const GET = proxy;
export const POST = proxy;
export const PUT = proxy;
export const PATCH = proxy;
export const DELETE = proxy;
export const HEAD = proxy;
export const OPTIONS = proxy;
