import { expect, test } from "@playwright/test";

const VERDO_ROUTES = [
  "/",
  "/inventories",
  "/batches",
  "/orders",
  "/retirements",
  "/mrv",
  "/partners",
  "/approvals",
  "/evidence/EV-101",
  "/audit",
  "/ask",
];

test.describe("security headers and CSP", () => {
  test("Verdo routes include security headers and omit X-Powered-By", async ({ request }) => {
    for (const path of ["/", "/approvals", "/evidence/EV-101"]) {
      const res = await request.get(path, { maxRedirects: 0 });
      expect(res.status(), `expected 200 on ${path}`).toBe(200);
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

  test("all Verdo routes load with zero CSP console violations", async ({ page }) => {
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

    for (const route of VERDO_ROUTES) {
      await page.goto(route);
      await page.waitForLoadState("networkidle");
    }

    expect(cspErrors).toEqual([]);
  });
});
