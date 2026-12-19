/**
 * End-to-end RBAC & role-visibility test suite.
 * Logs in as every defined role, enforces 401/403 checks, verifies every defined role
 * appears for Executive accounts, confirms explicit hidden-role reasons for scoped roles,
 * verifies dynamic role creation without code changes, and cleans up test state.
 */
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

const BASE = process.env.STANDLY_TEST_URL ?? "http://localhost:3000";
const POLICY_PATH = path.join(process.cwd(), "config", "rbac-policy.json");

const policy = JSON.parse(fs.readFileSync(POLICY_PATH, "utf-8"));
const allRoleIds = policy.roles.map((r) => r.id);

async function login(email, passcode) {
  const res = await fetch(`${BASE}/api/auth/login`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ email, passcode }),
  });
  assert.equal(res.status, 200, `Login failed for ${email}: ${res.status}`);
  const setCookie = res.headers.get("set-cookie") ?? "";
  const cookie = setCookie.split(";")[0];
  assert.ok(cookie.startsWith("standly_session="), `Missing session cookie for ${email}`);
  return { cookie, body: await res.json() };
}

async function run() {
  console.log(`\nChecking unauthenticated protection against ${BASE} ...`);
  const unauthDir = await fetch(`${BASE}/api/auth/directory`);
  assert.equal(unauthDir.status, 401, "Expected 401 on unauthenticated /api/auth/directory");
  const unauthMe = await fetch(`${BASE}/api/auth/me`);
  assert.equal(unauthMe.status, 401, "Expected 401 on unauthenticated /api/auth/me");
  const unauthHome = await fetch(`${BASE}/`, { redirect: "manual" });
  assert.ok(
    unauthHome.status === 307 || unauthHome.status === 302,
    `Expected redirect to /login for /, got ${unauthHome.status}`
  );
  console.log("  PASS unauthenticated routes & APIs blocked (401 / redirect to /login)");

  console.log("\nTesting every configured account & role:");
  const visibilityByRole = new Map();

  for (const acc of policy.accounts) {
    const { cookie } = await login(acc.email, acc.passcode);
    const dirRes = await fetch(`${BASE}/api/auth/directory`, { headers: { Cookie: cookie } });
    assert.equal(dirRes.status, 200, `Directory failed for ${acc.roleId}`);
    const dir = await dirRes.json();

    const visibleRoleIds = new Set(dir.visibleUsers.map((u) => u.roleId));
    visibilityByRole.set(acc.roleId, {
      visibleUsers: dir.visibleUsers.length,
      totalUsers: dir.totalUsersInSource,
      visibleRoleIds: Array.from(visibleRoleIds),
      hiddenRoles: dir.hiddenRoles,
      roleCoverage: dir.roleCoverage,
    });

    console.log(
      `  [${acc.roleId}] ${acc.name}: ${dir.visibleUsers.length}/${dir.totalUsersInSource} users visible | roles=[${Array.from(visibleRoleIds).join(", ")}] | hidden=${dir.hiddenRoles.length}`
    );

    // Every hidden role must carry an explicit non-empty reason (never silent omission)
    for (const hr of dir.hiddenRoles) {
      assert.ok(
        hr.reason && hr.reason.length > 5,
        `Hidden role ${hr.roleId} for ${acc.roleId} is missing an explicit reason`
      );
    }

    // Executive roles (c_level, vp, director) must see EVERY defined role and ALL users
    if (["c_level", "vp", "director"].includes(acc.roleId)) {
      const missingRoles = allRoleIds.filter((rid) => !visibleRoleIds.has(rid));
      assert.equal(
        missingRoles.length,
        0,
        `Executive role "${acc.roleId}" is missing roles in UI/API: ${missingRoles.join(", ")}`
      );
      assert.equal(
        dir.visibleUsers.length,
        dir.totalUsersInSource,
        `Executive role "${acc.roleId}" should see all ${dir.totalUsersInSource} users, saw ${dir.visibleUsers.length}`
      );
    }

    // Non-executive roles must have restricted actions blocked (403)
    if (!["c_level"].includes(acc.roleId)) {
      const denyRoleCreate = await fetch(`${BASE}/api/rbac/roles`, {
        method: "POST",
        headers: { "Content-Type": "application/json", Cookie: cookie },
        body: JSON.stringify({ id: "should_fail", label: "Should Fail" }),
      });
      assert.equal(
        denyRoleCreate.status,
        403,
        `Expected 403 for ${acc.roleId} creating a role, got ${denyRoleCreate.status}`
      );
    }
  }

  // Verify Executive strictly dominates Manager, Team Lead, and Team
  const cLevel = visibilityByRole.get("c_level");
  const manager = visibilityByRole.get("manager");
  const lead = visibilityByRole.get("team_lead");
  const team = visibilityByRole.get("team");
  assert.ok(cLevel.visibleUsers > manager.visibleUsers, "C-Level must see more users than Manager");
  assert.ok(manager.visibleUsers > lead.visibleUsers, "Manager must see more users than Team Lead");
  assert.ok(lead.visibleUsers > team.visibleUsers, "Team Lead must see more users than Team");
  console.log("  PASS hierarchy strictly monotonic (c_level > manager > team_lead > team)");

  // Verify audit endpoint confirms 0 missing roles for C-Level
  const cAcc = policy.accounts.find((a) => a.roleId === "c_level");
  const { cookie: cCookie } = await login(cAcc.email, cAcc.passcode);
  const auditRes = await fetch(`${BASE}/api/rbac/audit`, { headers: { Cookie: cCookie } });
  assert.equal(auditRes.status, 200);
  const audit = await auditRes.json();
  assert.equal(
    audit.missingRoles.length,
    0,
    `Audit reported missing roles for C-Level: ${JSON.stringify(audit.missingRoles)}`
  );
  console.log(`  PASS /api/rbac/audit: ${audit.visibleRoleCount}/${audit.definedRoleCount} defined roles covered (0 missing)`);

  // Verify dynamic role creation + deletion with zero code changes
  const createRes = await fetch(`${BASE}/api/rbac/roles`, {
    method: "POST",
    headers: { "Content-Type": "application/json", Cookie: cCookie },
    body: JSON.stringify({
      id: "qa_observer_test",
      label: "QA Observer",
      group: "custom",
      tier: 35,
      scope: "team",
      permissions: ["dashboard:view", "brief:read"],
      visibleRoleIds: ["team"],
    }),
  });
  assert.equal(createRes.status, 201, `Dynamic role create failed: ${createRes.status}`);
  const rolesAfter = await (await fetch(`${BASE}/api/rbac/roles`)).json();
  assert.ok(
    rolesAfter.roles.some((r) => r.id === "qa_observer_test"),
    "Newly created role did not appear in /api/rbac/roles"
  );
  const delRes = await fetch(`${BASE}/api/rbac/roles/qa_observer_test`, {
    method: "DELETE",
    headers: { Cookie: cCookie },
  });
  assert.equal(delRes.status, 200, "Cleanup DELETE for dynamic test role failed");
  console.log("  PASS dynamic runtime role creation & removal without code changes");

  // Confirm UI page HTML renders expected users/roles for C-Level & Manager
  const teamHtml = await (await fetch(`${BASE}/team`, { headers: { Cookie: cCookie } })).text();
  for (const label of ["C-Level", "VP", "Director", "Manager", "Team Lead", "Team"]) {
    assert.ok(teamHtml.includes(label), `Role label "${label}" missing from /team HTML for C-Level`);
  }
  const execHtml = await (await fetch(`${BASE}/executive`, { headers: { Cookie: cCookie } })).text();
  assert.ok(execHtml.includes("Executive overview"), "/executive page missing heading for C-Level");
  const mgrAcc = policy.accounts.find((a) => a.roleId === "manager");
  const { cookie: mCookie } = await login(mgrAcc.email, mgrAcc.passcode);
  const mgrExecHtml = await (await fetch(`${BASE}/executive`, { headers: { Cookie: mCookie } })).text();
  assert.ok(mgrExecHtml.includes("Access restricted"), "Manager should see Access restricted on /executive");
  console.log("  PASS UI SSR renders all 6 roles for C-Level and blocks /executive for Manager");

  console.log("\nALL RBAC VERIFICATION CHECKS PASSED.\n");
}

run().catch((err) => {
  console.error("\nRBAC VERIFICATION FAILED:", err);
  process.exit(1);
});
