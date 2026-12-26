const FALLBACK_ORIGIN = "https://standly.local";
const CONTROL_CHARS_RE = /[\u0000-\u001f\u007f]/;
const ENCODED_CONTROL_CHARS_RE = /%(?:0[0-9a-f]|1[0-9a-f]|7f)/i;

/**
 * Validates a post-login redirect target so only same-origin relative paths
 * starting with a single `/` are permitted. Everything else falls back to `/`.
 */
export function sanitizeRedirectPath(nextPath?: string | string[] | null): string {
  if (typeof nextPath !== "string" || nextPath.length === 0) {
    return "/";
  }
  if (nextPath !== nextPath.trim()) {
    return "/";
  }
  if (!nextPath.startsWith("/") || nextPath.startsWith("//") || nextPath.startsWith("/\\")) {
    return "/";
  }
  if (
    nextPath.includes("\\") ||
    CONTROL_CHARS_RE.test(nextPath) ||
    ENCODED_CONTROL_CHARS_RE.test(nextPath)
  ) {
    return "/";
  }
  try {
    const parsed = new URL(nextPath, FALLBACK_ORIGIN);
    if (
      parsed.origin !== FALLBACK_ORIGIN ||
      !parsed.pathname.startsWith("/") ||
      parsed.pathname.startsWith("//")
    ) {
      return "/";
    }
    return `${parsed.pathname}${parsed.search}${parsed.hash}`;
  } catch {
    return "/";
  }
}
