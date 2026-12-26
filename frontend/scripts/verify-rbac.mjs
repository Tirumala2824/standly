/**
 * End-to-end verification against FastAPI (via Next.js proxy) and SSR pages.
 * Confirms FastAPI enforces auth, RBAC, role visibility, dynamic role creation,
 * call detail transcripts, and voice agent gateway endpoints.
 * Needs a backend in STANDLY_MODE=demo (the account listing it reads exists only there).
 */
import assert from "node:assert/strict";

const BASE = process.env.STANDLY_TEST_URL ?? "http://localhost:3000";
const PASSCODES = {
  "cto@technova.example": "exec-cto",
  "vp.eng@technova.example": "exec-vp",
  "director.platform@technova.example": "exec-dir",
  "em.platform@technova.example": "mgr-eng",
  "rahul.sharma@technova.example": "lead-be",
  "divya.rao@technova.example": "team-fe",
};

async function login(email, passcode) {
  const res = await fetch(`${BASE}/api/auth/login`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ email, passcode }),
  });
  assert.equal(res.status, 200, `Login failed for ${email}: ${res.status}`);
  const setCookies = typeof res.headers.getSetCookie === "function"
    ? res.headers.getSetCookie()
    : (res.headers.get("set-cookie") ?? "").split(/,(?=\s*[A-Za-z0-9_-]+=)/);
  let sessionPair = "";
  let csrfPair = "";
  let csrfToken = "";
  for (const raw of setCookies) {
    const pair = raw.split(";")[0].trim();
    if (pair.startsWith("standly_session=")) sessionPair = pair;
    if (pair.startsWith("standly_csrf=")) {
      csrfPair = pair;
      csrfToken = decodeURIComponent(pair.slice("standly_csrf=".length));
    }
  }
  assert.ok(sessionPair.startsWith("standly_session="), `Missing session cookie for ${email}`);
  const cookie = csrfPair ? `${sessionPair}; ${csrfPair}` : sessionPair;
  const authHeaders = csrfToken
    ? { Cookie: cookie, "X-CSRF-Token": csrfToken }
    : { Cookie: cookie };
  return { cookie, csrfToken, authHeaders, body: await res.json() };
}

async function run() {
  console.log(`\nChecking unauthenticated protection against ${BASE} (proxied to FastAPI) ...`);
  for (const ep of ["/api/auth/directory", "/api/auth/me", "/api/employees", "/api/voice/status", "/api/calls"]) {
    const r = await fetch(`${BASE}${ep}`);
    assert.equal(r.status, 401, `Expected 401 on unauthenticated ${ep}, got ${r.status}`);
  }
  const unauthHome = await fetch(`${BASE}/`, { redirect: "manual" });
  assert.ok(unauthHome.status === 307 || unauthHome.status === 302, `Expected redirect for /, got ${unauthHome.status}`);
  console.log("  PASS unauthenticated APIs (401) and pages (redirect -> /login)");

  const meta = await (await fetch(`${BASE}/api/auth/accounts`)).json();
  const allRoleIds = meta.roles.map((r) => r.id);
  console.log(`\nLoaded ${meta.roles.length} roles and ${meta.accounts.length} accounts from FastAPI SQLite.`);

  const visibilityByRole = new Map();
  for (const acc of meta.accounts) {
    const passcode = PASSCODES[acc.email];
    assert.ok(passcode, `Missing test passcode mapping for ${acc.email}`);
    const { cookie, authHeaders } = await login(acc.email, passcode);

    const dirRes = await fetch(`${BASE}/api/auth/directory`, { headers: { Cookie: cookie } });
    assert.equal(dirRes.status, 200, `Directory failed for ${acc.roleId}`);
    const dir = await dirRes.json();

    const visibleRoleIds = new Set(dir.visibleUsers.map((u) => u.roleId));
    visibilityByRole.set(acc.roleId, dir);
    console.log(
      `  [${acc.roleId}] ${acc.name}: ${dir.visibleUsers.length}/${dir.totalUsersInSource} users | roles=[${Array.from(visibleRoleIds).join(", ")}] | hidden=${dir.hiddenRoles.length}`
    );

    for (const hr of dir.hiddenRoles) {
      assert.ok(hr.reason && hr.reason.length > 5, `Hidden role ${hr.roleId} missing explicit reason`);
    }

    if (["c_level", "vp", "director"].includes(acc.roleId)) {
      const missing = allRoleIds.filter((rid) => !visibleRoleIds.has(rid));
      assert.equal(missing.length, 0, `Executive role ${acc.roleId} missing roles: ${missing.join(", ")}`);
      assert.equal(dir.visibleUsers.length, dir.totalUsersInSource);
    }

    // Confirm voice gateway endpoint enforces auth & returns backend metadata
    const vs = await fetch(`${BASE}/api/voice/status`, { headers: { Cookie: cookie } });
    assert.equal(vs.status, 200);
    const vq = await fetch(`${BASE}/api/voice/query`, {
      method: "POST",
      headers: { "Content-Type": "application/json", ...authHeaders },
      body: JSON.stringify({ question: "open blockers" }),
    });
    assert.equal(vq.status, 200);
    const vqBody = await vq.json();
    assert.equal(vqBody.handledBy, "ai-service", "Expected voice query to be handled by ai-service");

    if (acc.roleId !== "c_level") {
      const denyRole = await fetch(`${BASE}/api/rbac/roles`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...authHeaders },
        body: JSON.stringify({ id: "should_fail", label: "Should Fail" }),
      });
      assert.equal(denyRole.status, 403, `Expected 403 for ${acc.roleId} creating role`);
    }
  }

  assert.ok(visibilityByRole.get("c_level").visibleUsers.length > visibilityByRole.get("manager").visibleUsers.length);
  assert.ok(visibilityByRole.get("manager").visibleUsers.length > visibilityByRole.get("team_lead").visibleUsers.length);
  assert.ok(visibilityByRole.get("team_lead").visibleUsers.length > visibilityByRole.get("team").visibleUsers.length);
  console.log("  PASS hierarchy strictly monotonic & FastAPI voice gateway verified for all 6 roles");

  // Executive audit & dynamic SQLite role CRUD
  const { cookie: cCookie, authHeaders: cAuthHeaders } = await login("cto@technova.example", PASSCODES["cto@technova.example"]);
  const audit = await (await fetch(`${BASE}/api/rbac/audit`, { headers: { Cookie: cCookie } })).json();
  assert.equal(audit.missingRoles.length, 0);
  console.log(`  PASS /api/rbac/audit: ${audit.visibleRoleCount}/${audit.definedRoleCount} roles covered (0 missing)`);

  const created = await fetch(`${BASE}/api/rbac/roles`, {
    method: "POST",
    headers: { "Content-Type": "application/json", ...cAuthHeaders },
    body: JSON.stringify({ id: "qa_observer_test", label: "QA Observer", group: "custom", tier: 35, scope: "team", visibleRoleIds: ["team"] }),
  });
  assert.equal(created.status, 201);
  const del = await fetch(`${BASE}/api/rbac/roles/qa_observer_test`, { method: "DELETE", headers: cAuthHeaders });
  assert.equal(del.status, 200);
  console.log("  PASS runtime role create & delete persisted in FastAPI SQLite");

  // Call detail endpoint (new GET /api/calls/{id})
  const calls = await (await fetch(`${BASE}/api/calls`, { headers: { Cookie: cCookie } })).json();
  const detail = await fetch(`${BASE}/api/calls/${calls[0].id}`, { headers: { Cookie: cCookie } });
  assert.equal(detail.status, 200);
  assert.ok("transcript" in (await detail.json()), "GET /api/calls/{id} must include transcript key");
  console.log("  PASS GET /api/calls/{id} returns transcript field");

  // SSR checks
  const teamHtml = await (await fetch(`${BASE}/team`, { headers: { Cookie: cCookie } })).text();
  for (const label of ["C-Level", "VP", "Director", "Manager", "Team Lead", "Team"]) {
    assert.ok(teamHtml.includes(label), `Missing role "${label}" on /team SSR`);
  }
  const { cookie: mCookie } = await login("em.platform@technova.example", PASSCODES["em.platform@technova.example"]);
  const mgrExecHtml = await (await fetch(`${BASE}/executive`, { headers: { Cookie: mCookie } })).text();
  assert.ok(mgrExecHtml.includes("Access restricted"));
  console.log("  PASS SSR renders all 6 roles for C-Level and blocks /executive for Manager");

  console.log("\nALL FASTAPI-BACKED RBAC & VOICE VERIFICATION CHECKS PASSED.\n");
}

run().catch((err) => {
  console.error("\nVERIFICATION FAILED:", err);
  process.exit(1);
});
