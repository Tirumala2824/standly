import assert from "node:assert/strict";
import { sanitizeRedirectPath } from "../lib/redirect.ts";

const cases = [
  // Safe same-origin relative paths
  ["/", "/"],
  ["/brief", "/brief"],
  ["/brief?date=2026-12-18", "/brief?date=2026-12-18"],
  ["/commitments?view=all&q=rahul%20mehta", "/commitments?view=all&q=rahul%20mehta"],
  ["/calls/42#transcript", "/calls/42#transcript"],

  // Empty, missing, or non-string values
  [undefined, "/"],
  [null, "/"],
  ["", "/"],
  [["/brief", "/team"], "/"],

  // Protocol-relative and external origins
  ["//example.com", "/"],
  ["///example.com", "/"],
  ["//example.com/brief", "/"],
  ["https://example.com", "/"],
  ["http://example.com/brief", "/"],
  ["javascript:alert(1)", "/"],

  // Backslash bypass attempts
  ["/\\example.com", "/"],
  ["\\example.com", "/"],
  ["/brief\\..\\evil", "/"],

  // Control characters and leading whitespace
  ["/brief\r\nSet-Cookie: a=b", "/"],
  ["/brief\n/evil", "/"],
  ["/\t/example.com", "/"],
  ["/brief\u0000", "/"],
  [" /brief", "/"],
];

for (const [input, expected] of cases) {
  const actual = sanitizeRedirectPath(input);
  assert.equal(
    actual,
    expected,
    `sanitizeRedirectPath(${JSON.stringify(input)}) => ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`,
  );
}

console.log(`PASS: ${cases.length} redirect sanitizer cases verified.`);
