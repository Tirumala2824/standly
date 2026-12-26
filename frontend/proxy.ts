import type { NextRequest } from "next/server";
import { NextResponse } from "next/server";

const SESSION_COOKIE = "standly_session";
const VERDO_ROUTE_PREFIXES = ["/verdo"] as const;

export function isVerdoRoute(pathname: string): boolean {
  return VERDO_ROUTE_PREFIXES.some(
    (prefix) => pathname === prefix || pathname.startsWith(`${prefix}/`),
  );
}

export function proxy(request: NextRequest) {
  if (isVerdoRoute(request.nextUrl.pathname)) {
    const requestHeaders = new Headers(request.headers);
    requestHeaders.set("x-verdo-route", "1");
    return NextResponse.next({
      request: { headers: requestHeaders },
    });
  }

  if (request.cookies.get(SESSION_COOKIE)?.value) {
    return NextResponse.next();
  }

  const nextPath = `${request.nextUrl.pathname}${request.nextUrl.search}`;
  const loginUrl = new URL(`/login?next=${encodeURIComponent(nextPath)}`, request.url);
  return NextResponse.redirect(loginUrl);
}

export const config = {
  matcher: [
    "/",
    "/access",
    "/accounts",
    "/ask",
    "/brief",
    "/calls",
    "/calls/:path*",
    "/commitments",
    "/dependencies",
    "/executive",
    "/integrations",
    "/items/:path*",
    "/me",
    "/review",
    "/team",
    "/verdo",
    "/verdo/:path*",
  ],
};
