/**
 * Unit/integration test suite verifying SSR fetch parallelism, await wave counts,
 * RBAC/auth guards, 403/404 fallbacks, and zero unhandled rejections across
 * RootLayout and all 10 refactored authenticated pages.
 *
 * Run with:
 *   node --conditions=react-server scripts/test-ssr-parallelism.mjs
 * Or benchmark mode (prints wave counts & simulated latency timings without asserting):
 *   node --conditions=react-server scripts/test-ssr-parallelism.mjs --benchmark
 */
import assert from "node:assert/strict";
import { register } from "node:module";

register("./ssr-loader.mjs", import.meta.url);

const BENCHMARK_MODE = process.argv.includes("--benchmark");
const SIMULATED_LATENCY_MS = Number(process.env.SSR_MOCK_LATENCY_MS ?? (BENCHMARK_MODE ? 40 : 12));

const unhandledRejections = [];
process.on("unhandledRejection", (reason) => {
  unhandledRejections.push(reason);
});

const MOCK_SESSION = {
  accountId: "acc-1",
  email: "cto@technova.example",
  name: "Asha Rao",
  title: "CTO",
  team: "Executive",
  roleId: "c_level",
  roleLabel: "C-Level",
  roleGroup: "executive",
  roleTone: "ink",
  scope: "all",
  permissions: [
    "brief:read",
    "commitments:verify",
    "calls:initiate",
    "calls:read_all",
    "calls:read_own",
    "executive:view",
  ],
  visibleRoleIds: ["c_level", "vp", "director", "manager", "team_lead", "team"],
};

const MOCK_LIMITED_SESSION = {
  ...MOCK_SESSION,
  roleId: "team",
  roleLabel: "Team",
  permissions: ["brief:read"],
};

const MOCK_DEMO_STATUS = {
  is_demo: true,
  clock: "2026-05-12T10:00:00Z",
  scenarios: [],
};

const MOCK_META = {
  visible_people_count: 14,
  calls_count: 28,
  total_updates_count: 42,
  latest_update_date: "2026-05-12",
  available_update_dates: ["2026-05-10", "2026-05-11", "2026-05-12"],
};

const MOCK_REPORT = {
  date: "2026-05-12",
  summary: {
    calls_completed: 6,
    eligible_engineers: 8,
    calls_pending: 1,
    calls_failed: 0,
    not_called_yet: 1,
    skipped_today: 0,
    updates_today: 6,
    needs_review: 1,
    new_insights: 1,
    active_blockers: 1,
    blockers_reported_today: 1,
    commitments_incomplete: 2,
    awaiting_verification: 1,
  },
  insights: [
    {
      id: "ins-1",
      kind: "recurring_blocker",
      severity: "high",
      title: "Staging DB credentials missing",
      body: "Blocked on staging DB credentials.",
      state: "open",
      needs_review: true,
      employees: ["Rahul Sharma"],
      evidence: [{ update_id: 1, employee: "Rahul Sharma", quote: "Still waiting on DB creds", date: "2026-05-12" }],
      recommended_action: "Assign an owner for DB credentials",
      days_reported: 3,
      first_seen: "2026-05-10",
    },
  ],
  not_called_yet: [],
};

const MOCK_DIRECTORY = {
  visibleUsers: [{ id: "u-1", name: "Rahul Sharma", roleId: "team_lead", roleLabel: "Team Lead", roleTone: "ink", team: "Platform", title: "Tech Lead", source: "seed" }],
  totalUsersInSource: 14,
  roleCoverage: [{ roleId: "team_lead", roleLabel: "Team Lead", roleTone: "ink", roleGroup: "engineering", roleTier: 20, visibleCount: 1, totalCount: 1, visible: true, reason: "" }],
  hiddenRoles: [],
  hiddenUsersCount: 0,
};

const MOCK_INSIGHT = {
  id: "ins-1",
  kind: "recurring_blocker",
  severity: "high",
  title: "Staging DB credentials missing",
  body: "Blocked on staging DB credentials.",
  state: "open",
  needs_review: true,
  employees: ["Rahul Sharma"],
  evidence: [{ update_id: 1, employee: "Rahul Sharma", quote: "Still waiting on DB creds", date: "2026-05-12" }],
  recommended_action: "Assign an owner for DB credentials",
  first_seen_date: "2026-05-10",
  actions: [],
  review_history: [],
};

const MOCK_ME = {
  employee: {
    id: 1,
    name: "Asha Rao",
    role: "CTO",
    consent: true,
    calling_window_start: "09:30",
    calling_window_end: "11:00",
    timezone: "Asia/Kolkata",
    language: "en",
    skip_date: null,
    skipping_today: false,
  },
  updates: [],
  commitments: [],
  promises: [],
  transcript_views: [],
  never_stored: ["performance_score"],
};

function defaultPayload(pathname) {
  if (pathname === "/api/auth/me") return MOCK_SESSION;
  if (pathname === "/api/meta/summary") return MOCK_META;
  if (pathname === "/api/demo/status") return MOCK_DEMO_STATUS;
  if (pathname === "/api/reports/daily") return MOCK_REPORT;
  if (pathname === "/api/actions") return [];
  if (pathname === "/api/dependencies/graph") return { as_of: "2026-05-12", nodes: [], edges: [], promises: [] };
  if (pathname === "/api/timeline") return [];
  if (pathname === "/api/employees") return [{ id: 1, name: "Rahul Sharma", team: "Platform", consent: true, calling_window_start: "09:30", calling_window_end: "11:00", skipping_today: false }];
  if (pathname === "/api/commitments") return [];
  if (pathname === "/api/insights") return [MOCK_INSIGHT];
  if (pathname.startsWith("/api/insights/")) return MOCK_INSIGHT;
  if (pathname === "/api/updates") return [];
  if (pathname === "/api/quality") return { by_kind: [] };
  if (pathname === "/api/auth/sessions") return { sessions: [{ id: "sess-1", current: true }] };
  if (pathname === "/api/me") return MOCK_ME;
  if (pathname === "/api/calls") return [];
  if (pathname === "/api/auth/directory") return MOCK_DIRECTORY;
  if (pathname === "/api/voice/status") return { mode: "browser_only" };
  throw new Error(`Unexpected mocked API path: ${pathname}`);
}

/**
 * Installs a mocked globalThis.fetch that records exact sequential await waves.
 * Requests started while no previous wave has completed belong to the same wave.
 * As soon as any request resolves, subsequent requests start a new wave.
 */
function createFetchTracker(options = {}) {
  const {
    latencyMs = SIMULATED_LATENCY_MS,
    latencyByPath = {},
    statusByPath = {},
    payloadByPath = {},
  } = options;

  let currentWave = 0;
  let waveSealed = true;
  const events = [];
  const inFlight = new Set();

  const mockFetch = async (input) => {
    const url = new URL(typeof input === "string" ? input : input.url);
    const pathname = url.pathname;
    if (waveSealed) {
      currentWave += 1;
      waveSealed = false;
    }
    const wave = currentWave;
    const startedAt = performance.now();
    const record = { pathname, search: url.search, wave, startedAt, endedAt: 0 };
    events.push(record);
    inFlight.add(record);

    const delay = latencyByPath[pathname] ?? latencyMs;
    await new Promise((resolve) => setTimeout(resolve, delay));

    record.endedAt = performance.now();
    inFlight.delete(record);
    waveSealed = true;

    const status = statusByPath[pathname] ?? 200;
    const body = pathname in payloadByPath ? payloadByPath[pathname] : defaultPayload(pathname);
    return new Response(JSON.stringify(body), {
      status,
      headers: { "Content-Type": "application/json" },
    });
  };

  return {
    mockFetch,
    events,
    getWaveCount: () => (events.length === 0 ? 0 : Math.max(...events.map((e) => e.wave))),
    getWaves: () => {
      const grouped = new Map();
      for (const e of events) {
        if (!grouped.has(e.wave)) grouped.set(e.wave, []);
        grouped.get(e.wave).push(e.pathname);
      }
      return Array.from(grouped.entries())
        .sort((a, b) => a[0] - b[0])
        .map(([, paths]) => paths);
    },
    waitForIdle: async () => {
      while (inFlight.size > 0) {
        await new Promise((resolve) => setTimeout(resolve, 5));
      }
    },
  };
}

async function runScenario(name, { cookies = [{ name: "standly_session", value: "tok" }], trackerOptions = {}, run }) {
  globalThis.__SSR_TEST_COOKIES__ = cookies;
  const tracker = createFetchTracker(trackerOptions);
  const prevFetch = globalThis.fetch;
  globalThis.fetch = tracker.mockFetch;
  const t0 = performance.now();
  let result;
  let error = null;
  try {
    result = await run();
  } catch (err) {
    error = err;
  } finally {
    await tracker.waitForIdle();
    globalThis.fetch = prevFetch;
  }
  const durationMs = Math.round(performance.now() - t0);
  return { name, result, error, durationMs, waveCount: tracker.getWaveCount(), waves: tracker.getWaves(), events: tracker.events };
}

function collectElements(node, pred, out = []) {
  if (!node || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    for (const item of node) collectElements(item, pred, out);
    return out;
  }
  if (pred(node)) out.push(node);
  if (node.props?.children) collectElements(node.props.children, pred, out);
  return out;
}

const [
  { default: RootLayout },
  { default: DashboardPage },
  { default: InsightPage },
  { default: MyStandlyPage },
  { default: CallsPage },
  { default: BriefPage },
  { default: CommitmentsPage },
  { default: DependenciesPage },
  { default: ReviewPage },
  { default: AskPage },
  { default: ExecutivePage },
  { NextNotFoundError },
] = await Promise.all([
  import("../app/layout.tsx"),
  import("../app/page.tsx"),
  import("../app/items/[id]/page.tsx"),
  import("../app/me/page.tsx"),
  import("../app/calls/page.tsx"),
  import("../app/brief/page.tsx"),
  import("../app/commitments/page.tsx"),
  import("../app/dependencies/page.tsx"),
  import("../app/review/page.tsx"),
  import("../app/ask/page.tsx"),
  import("../app/executive/page.tsx"),
  import("next/navigation"),
]);

const benchmarkRows = [];

function recordBenchmark(label, res) {
  benchmarkRows.push({
    route: label,
    waves: res.waveCount,
    durationMs: res.durationMs,
    wavePlan: res.waves.map((w) => `[${w.join(", ")}]`).join(" -> "),
  });
}

// 1. RootLayout
{
  const withCookie = await runScenario("RootLayout (with cookie)", {
    run: () => RootLayout({ children: null }),
  });
  recordBenchmark("RootLayout (cookie)", withCookie);

  const withoutCookie = await runScenario("RootLayout (no cookie)", {
    cookies: [],
    run: () => RootLayout({ children: null }),
  });
  recordBenchmark("RootLayout (no cookie)", withoutCookie);

  const invalidSession = await runScenario("RootLayout (expired cookie)", {
    trackerOptions: { statusByPath: { "/api/auth/me": 401, "/api/meta/summary": 401 } },
    run: () => RootLayout({ children: null }),
  });

  if (!BENCHMARK_MODE) {
    assert.equal(withCookie.error, null);
    assert.equal(withCookie.waveCount, 1, `RootLayout with cookie must take 1 wave, got ${withCookie.waveCount}: ${JSON.stringify(withCookie.waves)}`);
    assert.deepEqual(new Set(withCookie.waves[0]), new Set(["/api/auth/me", "/api/meta/summary"]));
    const headers = collectElements(withCookie.result, (el) => el.type?.name === "SiteHeader");
    assert.equal(headers.length, 1);
    assert.equal(headers[0].props.visiblePeopleCount, 14);
    assert.equal(headers[0].props.callsCount, 28);

    assert.equal(withoutCookie.error, null);
    assert.equal(withoutCookie.waveCount, 0, `RootLayout without cookie must skip fetches, got ${withoutCookie.waveCount}`);

    assert.equal(invalidSession.error, null);
    assert.equal(invalidSession.waveCount, 1);
    const invalidHeaders = collectElements(invalidSession.result, (el) => el.type?.name === "SiteHeader");
    assert.equal(invalidHeaders[0].props.user, null);
    assert.equal(invalidHeaders[0].props.visiblePeopleCount, 0);
    assert.equal(invalidHeaders[0].props.callsCount, 0);
  }
}

// 2. /items/[id]
{
  const withDate = await runScenario("/items/[id]?date=2026-05-12", {
    run: () => InsightPage({ params: Promise.resolve({ id: "ins-1" }), searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });
  recordBenchmark("/items/[id]?date=", withDate);

  const withoutDate = await runScenario("/items/[id] (no date)", {
    run: () => InsightPage({ params: Promise.resolve({ id: "ins-1" }), searchParams: Promise.resolve({}) }),
  });
  recordBenchmark("/items/[id]", withoutDate);

  const forbidden = await runScenario("/items/[id] (403)", {
    trackerOptions: { statusByPath: { "/api/insights/ins-1": 403 } },
    run: () => InsightPage({ params: Promise.resolve({ id: "ins-1" }), searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });

  const missing = await runScenario("/items/[id] (404)", {
    trackerOptions: { statusByPath: { "/api/insights/ins-1": 404 } },
    run: () => InsightPage({ params: Promise.resolve({ id: "ins-1" }), searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });

  if (!BENCHMARK_MODE) {
    assert.equal(withDate.error, null);
    assert.equal(withDate.waveCount, 2, `/items/[id]?date= must take 2 waves, got ${withDate.waveCount}: ${JSON.stringify(withDate.waves)}`);
    assert.deepEqual(new Set(withDate.waves[1]), new Set(["/api/insights/ins-1", "/api/commitments"]));

    assert.equal(withoutDate.error, null);
    assert.equal(withoutDate.waveCount, 3, `/items/[id] without date must take 3 waves, got ${withoutDate.waveCount}: ${JSON.stringify(withoutDate.waves)}`);
    assert.deepEqual(withoutDate.waves[1], ["/api/demo/status"]);
    assert.deepEqual(new Set(withoutDate.waves[2]), new Set(["/api/insights/ins-1", "/api/commitments"]));

    assert.equal(forbidden.error, null);
    assert.equal(forbidden.result?.type?.name, "AccessRestricted");

    assert.ok(missing.error instanceof NextNotFoundError, "404 insight must invoke notFound()");
  }
}

// 3. /me
{
  const ok = await runScenario("/me", {
    run: () => MyStandlyPage(),
  });
  recordBenchmark("/me", ok);

  const unlinked = await runScenario("/me (404 unlinked)", {
    trackerOptions: { statusByPath: { "/api/me": 404 } },
    run: () => MyStandlyPage(),
  });

  if (!BENCHMARK_MODE) {
    assert.equal(ok.error, null);
    assert.equal(ok.waveCount, 2, `/me must take 2 waves, got ${ok.waveCount}: ${JSON.stringify(ok.waves)}`);
    assert.deepEqual(new Set(ok.waves[1]), new Set(["/api/auth/sessions", "/api/me"]));

    assert.equal(unlinked.error, null);
    assert.equal(unlinked.waveCount, 2);
    const managers = collectElements(unlinked.result, (el) => el.type?.name === "SessionManager");
    assert.equal(managers.length, 1);
    assert.equal(managers[0].props.sessions.length, 1);
  }
}

// 4. /calls
{
  const ok = await runScenario("/calls", {
    run: () => CallsPage({ searchParams: Promise.resolve({}) }),
  });
  recordBenchmark("/calls", ok);

  const denied = await runScenario("/calls (unauthorized)", {
    trackerOptions: { payloadByPath: { "/api/auth/me": MOCK_LIMITED_SESSION } },
    run: () => CallsPage({ searchParams: Promise.resolve({}) }),
  });

  if (!BENCHMARK_MODE) {
    assert.equal(ok.error, null);
    assert.equal(ok.waveCount, 2, `/calls must take 2 waves, got ${ok.waveCount}: ${JSON.stringify(ok.waves)}`);
    assert.deepEqual(new Set(ok.waves[1]), new Set(["/api/demo/status", "/api/calls", "/api/employees"]));

    assert.equal(denied.error, null);
    assert.equal(denied.waveCount, 1, "Unauthorized /calls must not fire protected fetches");
    assert.equal(denied.result?.type?.name, "AccessRestricted");
  }
}

// 5. / (DashboardPage)
{
  const withDate = await runScenario("/?date=2026-05-12", {
    run: () => DashboardPage({ searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });
  recordBenchmark("/?date=", withDate);

  const withoutDate = await runScenario("/ (no date)", {
    run: () => DashboardPage({ searchParams: Promise.resolve({}) }),
  });
  recordBenchmark("/", withoutDate);

  if (!BENCHMARK_MODE) {
    assert.equal(withDate.error, null);
    assert.equal(withDate.waveCount, 2, `/?date= must take 2 waves, got ${withDate.waveCount}: ${JSON.stringify(withDate.waves)}`);
    assert.deepEqual(
      new Set(withDate.waves[1]),
      new Set(["/api/demo/status", "/api/reports/daily", "/api/dependencies/graph", "/api/timeline", "/api/actions", "/api/meta/summary", "/api/employees"]),
    );

    assert.equal(withoutDate.error, null);
    assert.equal(withoutDate.waveCount, 3, `/ without date must take 3 waves, got ${withoutDate.waveCount}: ${JSON.stringify(withoutDate.waves)}`);
    assert.deepEqual(
      new Set(withoutDate.waves[1]),
      new Set(["/api/demo/status", "/api/actions", "/api/meta/summary", "/api/employees"]),
    );
    assert.deepEqual(
      new Set(withoutDate.waves[2]),
      new Set(["/api/reports/daily", "/api/dependencies/graph", "/api/timeline"]),
    );
  }
}

// 6. /brief
{
  const withDate = await runScenario("/brief?date=2026-05-12", {
    run: () => BriefPage({ searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });
  recordBenchmark("/brief?date=", withDate);

  const withoutDate = await runScenario("/brief (no date)", {
    run: () => BriefPage({ searchParams: Promise.resolve({}) }),
  });
  recordBenchmark("/brief", withoutDate);

  if (!BENCHMARK_MODE) {
    assert.equal(withDate.error, null);
    assert.equal(withDate.waveCount, 2, `/brief?date= must take 2 waves, got ${withDate.waveCount}: ${JSON.stringify(withDate.waves)}`);
    assert.deepEqual(new Set(withDate.waves[1]), new Set(["/api/demo/status", "/api/reports/daily", "/api/commitments"]));

    assert.equal(withoutDate.error, null);
    assert.equal(withoutDate.waveCount, 3);
    assert.deepEqual(withoutDate.waves[1], ["/api/demo/status"]);
  }
}

// 7. /commitments
{
  const withDate = await runScenario("/commitments?date=2026-05-12", {
    run: () => CommitmentsPage({ searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });
  recordBenchmark("/commitments?date=", withDate);

  const withoutDate = await runScenario("/commitments (no date)", {
    run: () => CommitmentsPage({ searchParams: Promise.resolve({}) }),
  });
  recordBenchmark("/commitments", withoutDate);

  if (!BENCHMARK_MODE) {
    assert.equal(withDate.error, null);
    assert.equal(withDate.waveCount, 2, `/commitments?date= must take 2 waves, got ${withDate.waveCount}: ${JSON.stringify(withDate.waves)}`);
    assert.deepEqual(new Set(withDate.waves[1]), new Set(["/api/demo/status", "/api/commitments"]));

    assert.equal(withoutDate.error, null);
    assert.equal(withoutDate.waveCount, 3);
  }
}

// 8. /dependencies
{
  const withDate = await runScenario("/dependencies?date=2026-05-12", {
    run: () => DependenciesPage({ searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });
  recordBenchmark("/dependencies?date=", withDate);

  const withoutDate = await runScenario("/dependencies (no date)", {
    run: () => DependenciesPage({ searchParams: Promise.resolve({}) }),
  });
  recordBenchmark("/dependencies", withoutDate);

  if (!BENCHMARK_MODE) {
    assert.equal(withDate.error, null);
    assert.equal(withDate.waveCount, 2, `/dependencies?date= must take 2 waves, got ${withDate.waveCount}: ${JSON.stringify(withDate.waves)}`);
    assert.deepEqual(new Set(withDate.waves[1]), new Set(["/api/demo/status", "/api/dependencies/graph", "/api/insights", "/api/updates"]));

    assert.equal(withoutDate.error, null);
    assert.equal(withoutDate.waveCount, 3);
  }
}

// 9. /review
{
  const withDate = await runScenario("/review?date=2026-05-12", {
    run: () => ReviewPage({ searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });
  recordBenchmark("/review?date=", withDate);

  const withoutDate = await runScenario("/review (no date)", {
    run: () => ReviewPage({ searchParams: Promise.resolve({}) }),
  });
  recordBenchmark("/review", withoutDate);

  if (!BENCHMARK_MODE) {
    assert.equal(withDate.error, null);
    assert.equal(withDate.waveCount, 2, `/review?date= must take 2 waves, got ${withDate.waveCount}: ${JSON.stringify(withDate.waves)}`);
    assert.deepEqual(new Set(withDate.waves[1]), new Set(["/api/demo/status", "/api/insights", "/api/actions", "/api/quality"]));

    assert.equal(withoutDate.error, null);
    assert.equal(withoutDate.waveCount, 3);
    assert.deepEqual(new Set(withoutDate.waves[1]), new Set(["/api/demo/status", "/api/actions", "/api/quality"]));
    assert.deepEqual(withoutDate.waves[2], ["/api/insights"]);
  }
}

// 10. /ask
{
  const withDate = await runScenario("/ask?date=2026-05-12", {
    run: () => AskPage({ searchParams: Promise.resolve({ date: "2026-05-12" }) }),
  });
  recordBenchmark("/ask?date=", withDate);

  // Slow directory (80ms) vs fast meta (10ms): day fetches must start before directory completes!
  const withoutDate = await runScenario("/ask (no date, slow directory)", {
    trackerOptions: {
      latencyByPath: {
        "/api/auth/directory": BENCHMARK_MODE ? 120 : 60,
        "/api/meta/summary": BENCHMARK_MODE ? 20 : 10,
      },
    },
    run: () => AskPage({ searchParams: Promise.resolve({}) }),
  });
  recordBenchmark("/ask (slow dir)", withoutDate);

  if (!BENCHMARK_MODE) {
    assert.equal(withDate.error, null);
    assert.equal(withDate.waveCount, 2, `/ask?date= must take 2 waves, got ${withDate.waveCount}: ${JSON.stringify(withDate.waves)}`);
    assert.deepEqual(
      new Set(withDate.waves[1]),
      new Set(["/api/auth/directory", "/api/meta/summary", "/api/employees", "/api/voice/status", "/api/reports/daily", "/api/commitments", "/api/updates"]),
    );

    assert.equal(withoutDate.error, null);
    const dirEvent = withoutDate.events.find((e) => e.pathname === "/api/auth/directory");
    const reportEvent = withoutDate.events.find((e) => e.pathname === "/api/reports/daily");
    assert.ok(reportEvent.startedAt < dirEvent.endedAt, "/ask /api/reports/daily must start as soon as /api/meta/summary resolves, without waiting for /api/auth/directory");
  }
}

// 11. /executive
{
  const ok = await runScenario("/executive (slow directory)", {
    trackerOptions: {
      latencyByPath: {
        "/api/auth/directory": BENCHMARK_MODE ? 120 : 60,
        "/api/meta/summary": BENCHMARK_MODE ? 20 : 10,
      },
    },
    run: () => ExecutivePage(),
  });
  recordBenchmark("/executive (slow dir)", ok);

  const denied = await runScenario("/executive (unauthorized)", {
    trackerOptions: { payloadByPath: { "/api/auth/me": MOCK_LIMITED_SESSION } },
    run: () => ExecutivePage(),
  });

  if (!BENCHMARK_MODE) {
    assert.equal(ok.error, null);
    const dirEvent = ok.events.find((e) => e.pathname === "/api/auth/directory");
    const reportEvent = ok.events.find((e) => e.pathname === "/api/reports/daily");
    assert.ok(reportEvent.startedAt < dirEvent.endedAt, "/executive /api/reports/daily must start as soon as /api/meta/summary resolves, without waiting for /api/auth/directory");

    assert.equal(denied.error, null);
    assert.equal(denied.waveCount, 1, "Unauthorized /executive must not fire protected fetches");
    assert.equal(denied.result?.type?.name, "AccessRestricted");
  }
}

if (!BENCHMARK_MODE) {
  assert.equal(unhandledRejections.length, 0, `Unhandled promise rejections detected: ${unhandledRejections.map(String).join("; ")}`);
  console.log("ALL SSR PARALLELISM & WAVE-COUNT TESTS PASSED.");
}

console.log("\nSSR Wave & Timing Summary:");
for (const row of benchmarkRows) {
  console.log(`  ${row.route.padEnd(24)} | waves=${row.waves} | ${String(row.durationMs).padStart(4)}ms | ${row.wavePlan}`);
}
