import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { proxyApiRequest, validateProxyPath } from "../lib/api-proxy.ts";

describe("validateProxyPath", () => {
  it("accepts normal API path segments", () => {
    assert.equal(validateProxyPath(["auth", "login"], "/api/auth/login"), true);
    assert.equal(validateProxyPath(["insights", "ins-123"], "/api/insights/ins-123"), true);
    assert.equal(validateProxyPath(["reports", "daily.md"], "/api/reports/daily.md"), true);
  });

  it("rejects traversal, null bytes, backslashes, and encoded variants", () => {
    assert.equal(validateProxyPath([]), false);
    assert.equal(validateProxyPath(["..", "health"], "/api/../health"), false);
    assert.equal(validateProxyPath(["."], "/api/."), false);
    assert.equal(validateProxyPath(["%2e%2e", "health"], "/api/%2e%2e/health"), false);
    assert.equal(validateProxyPath(["%252e%252e", "health"], "/api/%252e%252e/health"), false);
    assert.equal(validateProxyPath(["auth", "a%00b"], "/api/auth/a%00b"), false);
    assert.equal(validateProxyPath(["auth", "a\0b"]), false);
    assert.equal(validateProxyPath(["auth", "a\\b"]), false);
    assert.equal(validateProxyPath(["auth", "%E0%A4%A"]), false);
    assert.equal(validateProxyPath(["health"], "/api/../health"), false);
  });
});

describe("proxyApiRequest", () => {
  it("rejects path traversal with 400 without calling upstream fetch", async () => {
    let fetchCalled = false;
    const req = new Request("http://localhost:3000/api/../health", { method: "GET" });
    const res = await proxyApiRequest(req, ["..", "health"], {
      rawPathname: "/api/../health",
      fetchImpl: async () => {
        fetchCalled = true;
        return new Response("ok");
      },
    });
    assert.equal(res.status, 400);
    assert.equal(fetchCalled, false);
    const body = await res.json();
    assert.equal(body.detail, "Invalid request path");
  });

  it("rejects oversized POST body via Content-Length with 413 without calling fetch", async () => {
    let fetchCalled = false;
    const req = new Request("http://localhost:3000/api/auth/login", {
      method: "POST",
      headers: { "content-type": "application/json", "content-length": "2048" },
      body: "x".repeat(2048),
    });
    const res = await proxyApiRequest(req, ["auth", "login"], {
      maxBodyBytes: 1024,
      fetchImpl: async () => {
        fetchCalled = true;
        return new Response("ok");
      },
    });
    assert.equal(res.status, 413);
    assert.equal(fetchCalled, false);
    const body = await res.json();
    assert.equal(body.detail, "Request body too large");
  });

  it("rejects oversized streamed POST body without Content-Length with 413 without calling fetch", async () => {
    let fetchCalled = false;
    const stream = new ReadableStream({
      start(controller) {
        controller.enqueue(new Uint8Array(600));
        controller.enqueue(new Uint8Array(600));
        controller.close();
      },
    });
    const req = new Request("http://localhost:3000/api/updates", {
      method: "POST",
      body: stream,
      duplex: "half",
    });
    const res = await proxyApiRequest(req, ["updates"], {
      maxBodyBytes: 1024,
      fetchImpl: async () => {
        fetchCalled = true;
        return new Response("ok");
      },
    });
    assert.equal(res.status, 413);
    assert.equal(fetchCalled, false);
  });

  it("returns 504 on upstream timeout and omits raw err.message", async () => {
    const req = new Request("http://localhost:3000/api/insights", { method: "GET" });
    const res = await proxyApiRequest(req, ["insights"], {
      timeoutMs: 40,
      upstreamBase: "http://internal-secret-host:8000",
      fetchImpl: (_input, init) =>
        new Promise((_resolve, reject) => {
          const hangTimer = setTimeout(() => {}, 10_000);
          init?.signal?.addEventListener("abort", () => {
            clearTimeout(hangTimer);
            const err = new Error("fetch failed: http://internal-secret-host:8000 timed out");
            err.name = "TimeoutError";
            reject(err);
          });
        }),
    });
    assert.equal(res.status, 504);
    const text = await res.text();
    assert.ok(!text.includes("internal-secret-host"));
    assert.ok(!text.includes("fetch failed"));
    const body = JSON.parse(text);
    assert.equal(body.detail, "Upstream API request timed out");
  });

  it("returns sanitized 502 on upstream network failure without exposing raw err.message", async () => {
    const req = new Request("http://localhost:3000/api/insights", { method: "GET" });
    const res = await proxyApiRequest(req, ["insights"], {
      upstreamBase: "http://internal-backend.local:8000",
      fetchImpl: async () => {
        throw new Error("connect ECONNREFUSED 10.0.0.42:8000 internal-backend.local");
      },
    });
    assert.equal(res.status, 502);
    const text = await res.text();
    assert.ok(!text.includes("ECONNREFUSED"));
    assert.ok(!text.includes("10.0.0.42"));
    assert.ok(!text.includes("internal-backend.local"));
    const body = JSON.parse(text);
    assert.equal(body.detail, "Upstream API unavailable");
  });

  it("forwards valid requests and strips hop-by-hop headers", async () => {
    let seenUrl = "";
    const req = new Request("http://localhost:3000/api/health?verbose=1", {
      method: "GET",
      headers: { "x-custom": "ok", connection: "keep-alive" },
    });
    const res = await proxyApiRequest(req, ["health"], {
      upstreamBase: "http://127.0.0.1:8000",
      fetchImpl: async (input, init) => {
        seenUrl = String(input);
        const hdrs = new Headers(init?.headers);
        assert.equal(hdrs.get("x-custom"), "ok");
        assert.equal(hdrs.get("connection"), null);
        return new Response(JSON.stringify({ status: "ok" }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      },
    });
    assert.equal(seenUrl, "http://127.0.0.1:8000/api/health?verbose=1");
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.status, "ok");
  });
});
