import { expect, test } from "@playwright/test";

const CORE_ROUTES = ["/", "/brief", "/review", "/dependencies", "/commitments", "/calls", "/team"];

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
});
