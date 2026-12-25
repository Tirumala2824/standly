import type { NextRequest } from "next/server";
import { NextResponse } from "next/server";

const SESSION_COOKIE = "standly_session";

export function proxy(request: NextRequest) {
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
  ],
};
