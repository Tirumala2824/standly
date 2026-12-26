import http from "node:http";
import https from "node:https";

import { expect, test } from "@playwright/test";

const CORE_ROUTES = ["/", "/brief", "/review", "/dependencies", "/commitments", "/calls", "/team"];

function rawGet(baseUrl: string, rawPath: string): Promise<{ status: number; body: string }> {
  return new Promise((resolve, reject) => {
    const parsed = new URL(baseUrl);
    const transport = parsed.protocol === "https:" ? https : http;
    const req = transport.request(
      {
        protocol: parsed.protocol,
        hostname: parsed.hostname,
        port: parsed.port || (parsed.protocol === "https:" ? 443 : 80),
        method: "GET",
        path: rawPath,
      },
      (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (chunk: Buffer) => chunks.push(chunk));
        res.on("end", () => {
          resolve({
            status: res.statusCode ?? 0,
            body: Buffer.concat(chunks).toString("utf8"),
          });
        });
      },
    );
    req.on("error", reject);
    req.end();
  });
}

test.describe("security headers, redirect validation, and CSP", () => {
  test("home and login responses include security headers and omit X-Powered-By", async ({ request }) => {
    for (const path of ["/", "/login"]) {
      const res = await request.get(path, { maxRedirects: 0 });
      const headers = res.headers();
      expect(headers["x-frame-options"]).toBe("DENY");
      expect(headers["x-content-type-options"]).toBe("nosniff");
      expect(headers["referrer-policy"]).toBe("strict-origin-when-cross-origin");
      expect(headers["permissions-policy"]).toBeTruthy();
      expect(headers["content-security-policy"]).toContain("default-src 'self'");
      expect(headers["content-security-policy"]).toContain("frame-ancestors 'none'");
      expect(headers["content-security-policy"]).toContain("object-src 'none'");
      expect(headers["content-security-policy"]).toContain("base-uri 'self'");
      expect(headers["content-security-policy"]).toContain("form-action 'self'");
      expect(headers["content-security-policy"]).toContain("font-src 'self'");
      expect(headers["content-security-policy"]).toContain("style-src 'self' 'unsafe-inline'");
      expect(headers["x-powered-by"]).toBeUndefined();
    }
  });

  test("unauthenticated login rejects unsafe next targets and preserves safe internal paths", async ({ page }) => {
    await page.goto("/login?next=//example.com");
    await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.waitForURL((u) => !u.pathname.startsWith("/login"));
    expect(new URL(page.url()).pathname).toBe("/");

    await page.context().clearCookies();

    await page.goto("/login?next=%2Fbrief%3Fdate%3D2026-12-18");
    await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.waitForURL((u) => u.pathname === "/brief");
    const dest = new URL(page.url());
    expect(dest.pathname).toBe("/brief");
    expect(dest.searchParams.get("date")).toBe("2026-12-18");
  });

  test("authenticated user requesting /login with unsafe next redirects to /", async ({ page, baseURL }) => {
    await page.goto("/login");
    await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.waitForURL((u) => !u.pathname.startsWith("/login"));

    const expectedOrigin = new URL(baseURL ?? "http://localhost:3010").origin;
    for (const unsafe of ["//example.com", "/\\example.com", "https://example.com"]) {
      await page.goto(`/login?next=${encodeURIComponent(unsafe)}`);
      await page.waitForURL((u) => !u.pathname.startsWith("/login"));
      expect(new URL(page.url()).origin).toBe(expectedOrigin);
      expect(new URL(page.url()).pathname).toBe("/");
    }
  });

  test("core routes load with zero CSP console violations", async ({ page }) => {
    const cspErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error" && /content security policy/i.test(msg.text())) {
        cspErrors.push(msg.text());
      }
    });
    page.on("pageerror", (err) => {
      if (/content security policy/i.test(err.message)) {
        cspErrors.push(err.message);
      }
    });

    await page.goto("/login");
    await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.waitForURL((u) => !u.pathname.startsWith("/login"));

    for (const route of CORE_ROUTES) {
      await page.goto(route);
      await page.waitForLoadState("networkidle");
    }

    expect(cspErrors).toEqual([]);
  });

  test("API proxy forwards /api/health and rejects traversal and delimiter injection", async ({
    baseURL,
  }) => {
    const origin = baseURL ?? "http://localhost:3010";

    const health = await rawGet(origin, "/api/health");
    expect(health.status).toBe(200);

    for (const invalidPath of [
      "/api/..%2fopenapi.json",
      "/api/%2e%2e%2fopenapi.json",
      "/api/health%5ctest",
      "/api/health%3finjected=1",
      "/api/health%23/nonexistent",
    ]) {
      const res = await rawGet(origin, invalidPath);
      expect(res.status, `expected 400 for ${invalidPath}`).toBe(400);
    }

    // Next.js normalizes `/api/%2e%2e/openapi.json` before route dispatch (404),
    // and any dot-segment reaching the proxy is rejected with 400.
    const dotSegmentRes = await rawGet(origin, "/api/%2e%2e/openapi.json");
    expect([400, 404]).toContain(dotSegmentRes.status);
    expect(dotSegmentRes.body).not.toContain('"openapi"');
  });
});
