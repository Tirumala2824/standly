import { getJSONOr, todayIST } from "./api";
import type { DemoStatus } from "./types";

/** The backend's clock and run mode. In demo mode the clock is pinned, so "today" is the demo day. */
export async function getAppContext(cookieHeader: string): Promise<{ status: DemoStatus | null; today: string }> {
  const status = await getJSONOr<DemoStatus | null>("/api/demo/status", cookieHeader, null);
  const today = status?.clock ? status.clock.slice(0, 10) : todayIST();
  return { status, today };
}

export function isIsoDate(value: string | undefined): value is string {
  return Boolean(value && /^\d{4}-\d{2}-\d{2}$/.test(value));
}

/**
 * Starts `getAppContext(cookieHeader)` immediately and resolves the effective date.
 * - When `requestedDate` is a valid ISO date, `loadByDate(requestedDate)` starts
 *   immediately in parallel with `getAppContext(cookieHeader)`.
 * - Otherwise, `loadByDate(ctx.today)` chains onto `getAppContext(cookieHeader)` so
 *   date-independent sibling fetches in an outer `Promise.all` are never blocked.
 */
export function resolveDateWithContext<T>(
  cookieHeader: string,
  requestedDate: string | undefined,
  loadByDate: (date: string) => Promise<T>,
): Promise<{ status: DemoStatus | null; today: string; date: string; data: T }> {
  const contextPromise = getAppContext(cookieHeader);
  if (isIsoDate(requestedDate)) {
    return Promise.all([contextPromise, loadByDate(requestedDate)]).then(([ctx, data]) => ({
      ...ctx,
      date: requestedDate,
      data,
    }));
  }
  return contextPromise.then(async (ctx) => ({
    ...ctx,
    date: ctx.today,
    data: await loadByDate(ctx.today),
  }));
}

export function shiftDate(iso: string, days: number): string {
  const d = new Date(`${iso}T00:00:00Z`);
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().slice(0, 10);
}
