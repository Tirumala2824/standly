const DISALLOWED_SEGMENT_CHARS_RE = /[/\\?#\0]/;

/**
 * Returns true if a URL-decoded path segment is safe to forward to the upstream
 * `/api/` proxy without risking path traversal or URL delimiter injection.
 */
export function isValidProxySegment(segment: string): boolean {
  if (segment.length === 0 || segment === "." || segment === "..") {
    return false;
  }
  return !DISALLOWED_SEGMENT_CHARS_RE.test(segment);
}

/**
 * Validates and encodes proxy path segments and resolves them against the
 * configured upstream base URL, guaranteeing the resulting URL remains on the
 * same origin under `<basePath>/api/`.
 */
export function buildUpstreamProxyUrl(
  upstreamBase: string,
  pathSegments: readonly string[],
  search = "",
): URL | null {
  if (!Array.isArray(pathSegments) || pathSegments.length === 0) {
    return null;
  }

  for (const segment of pathSegments) {
    if (typeof segment !== "string" || !isValidProxySegment(segment)) {
      return null;
    }
  }

  let base: URL;
  try {
    base = new URL(upstreamBase);
  } catch {
    return null;
  }

  const basePath = base.pathname.replace(/\/+$/, "");
  const apiPrefix = `${basePath}/api/`;
  const encodedPath = pathSegments.map(encodeURIComponent).join("/");

  let target: URL;
  try {
    target = new URL(`${apiPrefix}${encodedPath}`, base);
  } catch {
    return null;
  }

  if (search) {
    target.search = search;
  }

  if (
    target.origin !== base.origin ||
    !target.pathname.startsWith(apiPrefix) ||
    target.pathname.length <= apiPrefix.length
  ) {
    return null;
  }

  return target;
}
