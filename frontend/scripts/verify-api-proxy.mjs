import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { buildUpstreamProxyUrl, isValidProxySegment } from "../lib/api-proxy.ts";

describe("isValidProxySegment", () => {
  it("accepts normal API path segments and resource identifiers", () => {
    for (const seg of [
      "health",
      "v1",
      "550e8400-e29b-41d4-a716-446655440000",
      "rahul-mehta",
      "item_42.json",
      "john doe",
      "a+b=c",
    ]) {
      assert.equal(isValidProxySegment(seg), true, `expected valid segment: ${JSON.stringify(seg)}`);
    }
  });

  it("rejects empty segments, dot segments, and delimiter or null characters", () => {
    for (const seg of [
      "",
      ".",
      "..",
      "../openapi.json",
      "foo/bar",
      "foo\\bar",
      "..\\openapi.json",
      "health?injected=1",
      "health#",
      "health#fragment",
      "health\0null",
    ]) {
      assert.equal(isValidProxySegment(seg), false, `expected invalid segment: ${JSON.stringify(seg)}`);
    }
  });
});

describe("buildUpstreamProxyUrl", () => {
  const BASE = "http://127.0.0.1:8010";

  it("builds a valid upstream URL for normal paths and query strings", () => {
    const health = buildUpstreamProxyUrl(BASE, ["health"]);
    assert.equal(health?.toString(), "http://127.0.0.1:8010/api/health");

    const withQuery = buildUpstreamProxyUrl(BASE, ["brief", "daily"], "?date=2026-12-18&team=core");
    assert.equal(
      withQuery?.toString(),
      "http://127.0.0.1:8010/api/brief/daily?date=2026-12-18&team=core",
    );
  });

  it("re-encodes legitimate percent-encoded resource IDs safely", () => {
    const spaced = buildUpstreamProxyUrl(BASE, ["employees", "rahul mehta"]);
    assert.equal(spaced?.toString(), "http://127.0.0.1:8010/api/employees/rahul%20mehta");

    const uuid = buildUpstreamProxyUrl(BASE, ["calls", "550e8400-e29b-41d4-a716-446655440000"]);
    assert.equal(
      uuid?.toString(),
      "http://127.0.0.1:8010/api/calls/550e8400-e29b-41d4-a716-446655440000",
    );

    // Double-encoded traversal sequences remain inert literal segments
    const doubleEncoded = buildUpstreamProxyUrl(BASE, ["items", "%2e%2e"]);
    assert.equal(doubleEncoded?.toString(), "http://127.0.0.1:8010/api/items/%252e%252e");
  });

  it("preserves base path prefixes in STANDLY_API_URL", () => {
    const withPrefix = buildUpstreamProxyUrl("http://127.0.0.1:8010/standly", ["health"]);
    assert.equal(withPrefix?.toString(), "http://127.0.0.1:8010/standly/api/health");

    const withTrailingSlash = buildUpstreamProxyUrl(
      "http://127.0.0.1:8010/standly/",
      ["auth", "accounts"],
      "?active=true",
    );
    assert.equal(
      withTrailingSlash?.toString(),
      "http://127.0.0.1:8010/standly/api/auth/accounts?active=true",
    );
  });

  it("rejects traversal, dot segments, backslashes, query/fragment delimiters, and null bytes", () => {
    const invalidInputs = [
      [],
      [""],
      ["health", ""],
      ["."],
      [".."],
      ["..", "openapi.json"],
      ["../openapi.json"],
      ["health", "..", "openapi.json"],
      ["foo\\bar"],
      ["..\\openapi.json"],
      ["health?injected=1"],
      ["health#", "nonexistent"],
      ["health\0"],
    ];

    for (const segments of invalidInputs) {
      assert.equal(
        buildUpstreamProxyUrl(BASE, segments),
        null,
        `expected null for segments ${JSON.stringify(segments)}`,
      );
    }
  });

  it("returns null when upstreamBase is not a valid URL", () => {
    assert.equal(buildUpstreamProxyUrl("not-a-valid-url", ["health"]), null);
  });
});
