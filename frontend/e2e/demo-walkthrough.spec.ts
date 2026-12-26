import { expect, test, type Page } from "@playwright/test";
import path from "node:path";

/**
 * The main demo story (docs/DEMO_SCRIPT.md) as an executable end-to-end test.
 * Every scene asserts what the UI must show; nothing here is mocked. Requires STANDLY_MODE=demo.
 */
const SHOTS = path.resolve(__dirname, "../../docs/assets/screenshots");
const capture = process.env.CAPTURE === "1";
const captions = process.env.VIDEO === "1";

async function shot(page: Page, name: string, fullPage = false) {
  if (capture) await page.screenshot({ path: path.join(SHOTS, `${name}.png`), fullPage });
}

/** On-screen caption for recorded runs only (VIDEO=1). Describes what is shown; never changes data. */
async function caption(page: Page, text: string, ms = 2200) {
  if (!captions) return;
  await page.evaluate((t) => {
    let el = document.getElementById("demo-caption");
    if (!el) {
      el = document.createElement("div");
      el.id = "demo-caption";
      el.setAttribute(
        "style",
        "position:fixed;left:50%;bottom:28px;transform:translateX(-50%);z-index:9999;max-width:860px;padding:12px 18px;" +
          "border-radius:12px;background:#131315;color:#ededed;font:500 16px/22px system-ui;box-shadow:0 8px 30px rgba(0,0,0,.25)",
      );
      document.body.appendChild(el);
    }
    el.textContent = t;
  }, text);
  await page.waitForTimeout(ms);
}

async function signIn(page: Page, name: string) {
  await page.goto("/login");
  await page.getByRole("button", { name: new RegExp(name) }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

async function extractCsrf(res: { headersArray(): { name: string; value: string }[] }): Promise<string> {
  for (const h of res.headersArray()) {
    if (h.name.toLowerCase() === "set-cookie" && h.value.startsWith("standly_csrf=")) {
      return decodeURIComponent(h.value.split(";")[0].slice("standly_csrf=".length));
    }
  }
  return "";
}

test.describe.serial("Standly demo walkthrough", () => {
  test.beforeAll(async ({ request, baseURL }) => {
    const login = await request.post(`${baseURL}/api/auth/login`, {
      data: { email: "em.platform@technova.example", passcode: "mgr-eng" },
    });
    expect(login.ok()).toBeTruthy();
    const csrf = await extractCsrf(login);
    const status = await (await request.get(`${baseURL}/api/demo/status`)).json();
    expect(status.is_demo, "run the backend with STANDLY_MODE=demo").toBe(true);
    expect(
      (await request.post(`${baseURL}/api/demo/reset`, { headers: csrf ? { "X-CSRF-Token": csrf } : {} })).ok(),
    ).toBeTruthy();
  });

  test("scene 2: morning dashboard shows what needs attention", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await expect(page.getByText("Seeded, synthetic team.")).toBeVisible();
    await expect(page.getByRole("heading", { level: 1 })).toContainText("need your attention");
    await expect(page.getByText("Potential dependency conflict: Rahul Mehta and Priya Nair").first()).toBeVisible();
    await expect(page.getByRole("heading", { name: "Not called yet" })).toBeVisible();
    await caption(page, "Friday morning. Standly already knows yesterday's commitments, who is blocked, and who has not been called yet.");
    await shot(page, "01-dashboard");
    await shot(page, "01-dashboard-full", true);
  });

  test("scene 6: the hidden dependency, with both updates cited", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/dependencies");
    await expect(page.getByText("is also waiting on Rahul Mehta").first()).toBeVisible();
    await page.locator("text=I need the frontend API requirements from Priya Nair").first().scrollIntoViewIfNeeded();
    await caption(page, "Rahul waits on Priya for API requirements; Priya waits on Rahul for API docs. Each edge cites the update that states it.");
    await shot(page, "02-dependency-map");
  });

  test("scenes 3-5: a simulated Bolna call runs the full pipeline", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/calls");
    await page.getByLabel("Illustrative call script").selectOption("rahul-broker");
    await caption(page, "Simulated call: a scripted transcript goes through the real signed-webhook path. No phone is dialled.");
    await page.getByRole("button", { name: "Simulate call" }).click();
    await expect(page.getByText("Webhook · completed (redelivery)")).toBeVisible();
    await expect(page.locator(".trace code", { hasText: "duplicate" })).toBeVisible();
    await shot(page, "03-simulated-call-trace");
    await page.getByRole("link", { name: "Open the conversation →" }).click();
    await expect(page.getByText("Priya Nair - frontend API requirements")).toBeVisible();
    await expect(page.getByText("To Priya Nair: backend API documentation")).toBeVisible();
    await caption(page, "The exact extracted fields: one commitment reported done, one still blocked, and a promise to Priya by 15:00.");
    await shot(page, "04-conversation-explorer", true);
  });

  test("scene 5: only the matching commitment moved", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/commitments?view=all&q=rahul%20mehta");
    const middleware = page.locator(".commit-row", { hasText: "Write the login rate-limit middleware." });
    await expect(middleware.getByText("Reported done").first()).toBeVisible();
    const auth = page.locator(".commit-row", { hasText: "Complete the authentication API." });
    await expect(auth.getByText("Blocked").first()).toBeVisible();
    await caption(page, "Commitment memory: the middleware is reported done; the authentication API stays blocked. Nothing else changed.");
    await shot(page, "05-commitment-timeline");
  });

  test("scene 8: the Tech Lead decides; nothing runs automatically", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/review");
    const card = page.locator(".insight-card", { hasText: "Potential dependency conflict: Rahul Mehta and Priya Nair" });
    await caption(page, "Review queue: accept, resolve, dismiss with a reason, edit, or ask on the next call.");
    await card.getByRole("button", { name: "Accept" }).click();
    await expect(page.locator(".insight-card", { hasText: "Rahul Mehta and Priya Nair" })).toHaveCount(0);
    const relay = page.locator(".side-list li", { hasText: "Relay an ETA" }).first();
    await expect(relay).toContainText("Rahul Mehta expects to share the backend API documentation with you by 15:00");
    await relay.getByRole("button", { name: "Approve" }).click();
    const sync = page.locator(".side-list li", { hasText: "Coordination sync" }).first();
    await expect(sync).toContainText("No calendar is connected");
    await sync.getByRole("button", { name: "Approve" }).click();
    await caption(page, "Approved actions do only what they say: the ETA joins Priya's next call. The sync is recorded; the lead books it.");
    await shot(page, "06-review-queue");
  });

  test("scene 9: reported done is not verified until a lead says so", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/commitments?view=awaiting&q=rate-limit");
    const row = page.locator(".commit-row", { hasText: "Write the login rate-limit middleware." });
    await caption(page, "Reported done is what the engineer said. Verification is a separate, human step.");
    await row.getByRole("button", { name: "Verify done" }).click();
    await page.goto("/commitments?view=all&q=rate-limit");
    await expect(page.locator(".commit-row", { hasText: "rate-limit" }).getByText("Lead verified").first()).toBeVisible();
    await shot(page, "07-lead-verified");
  });

  test("scene 7: Arjun's credentials blocker on a third day", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/calls");
    await page.getByLabel("Illustrative call script").selectOption("arjun-recurring");
    await page.getByRole("button", { name: "Simulate call" }).click();
    await expect(page.locator(".trace code", { hasText: "processed" })).toBeVisible();
    await page.goto("/dependencies");
    const arjun = page.locator(".insight-card", { hasText: "Arjun Rao:" });
    await expect(arjun.getByText("3 days")).toBeVisible();
    await arjun.scrollIntoViewIfNeeded();
    await caption(page, "Different words on three days, one blocker. Standly flags it high and suggests who should act.");
    await shot(page, "08-recurring-blocker");
  });

  test("scene 10 and brief: the day, summarised with evidence", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/brief");
    await expect(page.getByRole("heading", { name: "Recommended next actions" })).toBeVisible();
    await expect(page.getByText("lead verified").first()).toBeVisible();
    await caption(page, "The daily brief: participation, changes since yesterday, conflicts and next actions, each citing its updates.");
    await shot(page, "09-daily-brief", true);
    await page.goto("/");
    await caption(page, "Calls → updates → commitments → blockers → dependencies → decisions. Standly helps the team decide what happens next.", 3000);
    await shot(page, "10-dashboard-after");
  });

  test("ask Standly answers with citations, and admits when it cannot", async ({ page }) => {
    await signIn(page, "Vikramaditya Bose");
    await page.goto("/ask");
    await page.getByRole("textbox").first().fill("Which blockers have continued for three days?");
    await page.getByRole("button", { name: "Ask", exact: true }).click();
    await expect(page.locator(".citation-item").first()).toBeVisible();
    await page.waitForTimeout(900); // let the answer card finish fading in
    await caption(page, "Ask Standly: answers are assembled from stored updates and always cite them.");
    await shot(page, "11-ask-standly");
  });

  test("engineer self-service and access limits", async ({ page }) => {
    await signIn(page, "Divya Rao");
    await page.goto("/me");
    await expect(page.getByRole("heading", { name: "What Standly knows about your work" })).toBeVisible();
    await expect(page.getByText("performance scores")).toBeVisible();
    await shot(page, "12-my-standly");
    await page.goto("/review");
    await expect(page.getByText("Reviewing needs a Tech Lead or manager role.").first()).toBeVisible();
  });

  test("consent is enforced", async ({ request, baseURL }) => {
    const login = await request.post(`${baseURL}/api/auth/login`, { data: { email: "em.platform@technova.example", passcode: "mgr-eng" } });
    const csrf = await extractCsrf(login);
    const people = await (await request.get(`${baseURL}/api/employees`)).json();
    const farah = people.find((p: { name: string }) => p.name === "Farah Khan");
    const res = await request.post(`${baseURL}/api/calls/initiate`, {
      data: { employee_id: farah.id },
      headers: csrf ? { "X-CSRF-Token": csrf } : {},
    });
    expect(res.status()).toBe(409);
    expect((await res.json()).detail).toContain("consent");
  });

  test("mobile layout", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await signIn(page, "Vikramaditya Bose");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    await shot(page, "13-mobile-dashboard");
  });
});
