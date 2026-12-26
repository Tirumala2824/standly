import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

const VERDO_ROUTES: { path: string; title: string; heading: RegExp }[] = [
  { path: "/", title: "Daily Overview | Verdo", heading: /Daily carbon desk overview/i },
  { path: "/inventories", title: "Emissions Inventories | Verdo", heading: /Emissions inventories/i },
  { path: "/batches", title: "Credit Batches | Verdo", heading: /Credit batches/i },
  { path: "/orders", title: "B2B Orders | Verdo", heading: /B2B orders/i },
  { path: "/retirements", title: "Retirements | Verdo", heading: /Retirements/i },
  { path: "/mrv", title: "MRV Rounds | Verdo", heading: /MRV rounds/i },
  { path: "/partners", title: "Partner Accounts | Verdo", heading: /Partner accounts/i },
  { path: "/approvals", title: "Approvals Queue | Verdo", heading: /Approvals queue/i },
  {
    path: "/evidence/EV-101",
    title: "Evidence EV-101 — Q4 2026 Consolidated Emissions Ledger Rollup | Verdo",
    heading: /Q4 2026 Consolidated Emissions Ledger Rollup/i,
  },
  { path: "/audit", title: "Audit Log | Verdo", heading: /Audit log/i },
  { path: "/ask", title: "Ask Desk | Verdo", heading: /Ask Verdo/i },
];

test.describe("Verdo Carbon Desk", () => {
  test("all 10 core routes + /ask render valid Verdo shell with zero Standly labels and pass axe WCAG AA", async ({
    page,
  }) => {
    for (const route of VERDO_ROUTES) {
      await page.goto(route.path, { waitUntil: "networkidle" });
      await expect(page).toHaveTitle(route.title);
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(route.heading);

      // Verdo branding and zero Standly domain leakage in shell
      const header = page.locator("header.topbar");
      await expect(header.getByRole("link", { name: "Verdo home" })).toBeVisible();
      await expect(header).not.toContainText(/Standly|Blockers|Commitments|Calls|Standup/i);

      // Skip link present
      await expect(page.locator("body > a.skip-link[href='#main-content']")).toHaveCount(1);

      // Zero horizontal overflow at desktop viewport
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth > document.documentElement.clientWidth,
      );
      expect(overflow, `horizontal overflow on ${route.path}`).toBe(false);

      // WCAG 2.1/2.2 A/AA axe scan
      const axe = await new AxeBuilder({ page })
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
      const serious = axe.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(
        serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`),
        `axe violations on ${route.path}`,
      ).toEqual([]);
    }
  });

  test("URL-synced filters on /batches persist across reload and show empty state with reset", async ({
    page,
  }) => {
    await page.goto("/batches", { waitUntil: "networkidle" });

    // Filter by methodology and status
    await page.getByLabel("Methodology").selectOption("VM0047 Afforestation");
    await page.getByRole("button", { name: "Available", exact: true }).click();

    await expect(page).toHaveURL(/methodology=VM0047\+Afforestation|methodology=VM0047%20Afforestation/);
    await expect(page).toHaveURL(/status=available/);
    await expect(page.locator("tbody tr")).toHaveCount(1);
    await expect(page.locator("tbody")).toContainText("BCH-VCS-2418");

    // Reload preserves exact filtered state
    await page.reload({ waitUntil: "networkidle" });
    await expect(page.locator("tbody tr")).toHaveCount(1);
    await expect(page.locator("tbody")).toContainText("BCH-VCS-2418");

    // Search with no matching rows displays empty state and reset link
    await page.getByLabel("Search credit batches").fill("zzzz-no-match");
    await page.getByRole("button", { name: "Apply" }).click();
    await expect(page).toHaveURL(/q=zzzz-no-match/);
    await expect(page.getByText("No credit batches match these filters")).toBeVisible();

    await page.getByRole("link", { name: "Clear filters" }).click();
    await expect(page).toHaveURL(/\/batches$/);
    await expect(page.locator("tbody tr")).toHaveCount(5);
  });

  test("clicking metric figures on / and /batches navigates to /evidence/[id] with matching provenance", async ({
    page,
  }) => {
    await page.goto("/", { waitUntil: "networkidle" });
    await page.locator(".verdo-kpi-value a").first().click();
    await expect(page).toHaveURL(/\/evidence\/EV-101$/);
    await expect(page.getByRole("heading", { level: 1 })).toContainText(
      "Q4 2026 Consolidated Emissions Ledger Rollup",
    );
    await expect(page.locator("main")).toContainText("GHG-2026-Q4-ROLLUP-01");

    // Also click a ledger figure on /batches
    await page.goto("/batches", { waitUntil: "networkidle" });
    await page.locator("tbody tr").first().locator("a.evidence-link").first().click();
    await expect(page).toHaveURL(/\/evidence\/EV-106$/);
    await expect(page.getByRole("heading", { level: 1 })).toContainText(
      "Verra VCS-2418 Issuance & Buffer Pool Manifest",
    );
  });

  test("keyboard-only approval workflow approves pending retirement and appends immutable audit entry", async ({
    page,
  }) => {
    await page.goto("/approvals", { waitUntil: "networkidle" });

    // Skip link works via keyboard
    await page.keyboard.press("Tab");
    await expect(page.locator("a.skip-link")).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.locator("#main-content")).toBeFocused();

    // Activate pending retirement approval via keyboard
    const approveBtn = page.getByRole("button", { name: "Approve RET-7104" });
    await approveBtn.focus();
    await expect(approveBtn).toBeFocused();
    await page.keyboard.press("Enter");

    const noteInput = page.getByLabel(/Audit note for approval \(APR-901\)/i);
    await expect(noteInput).toBeVisible();
    await noteInput.fill("Serials verified against Puro manifest.");

    const confirmBtn = page.getByRole("button", { name: "Confirm approval of RET-7104" });
    await confirmBtn.focus();
    await page.keyboard.press("Enter");

    // Live status announcement confirms approval and audit entry ID
    const liveBanner = page.locator(".live-banner[role='status']");
    await expect(liveBanner).toBeVisible();
    await expect(liveBanner).toContainText(/APR-901 \(RET-7104\) marked approved/);
    await expect(liveBanner).toContainText(/AUD-\d+/);

    // Navigate to /audit and verify new immutable audit entry exists
    await page.goto("/audit", { waitUntil: "networkidle" });
    await expect(page.locator("tbody")).toContainText("Serials verified against Puro manifest.");
    await expect(page.locator("tbody")).toContainText("RET-7104");
  });

  test("captures desktop verification screenshots when CAPTURE_VERDO=1", async ({ page }) => {
    test.skip(process.env.CAPTURE_VERDO !== "1", "Screenshot capture disabled");

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/", { waitUntil: "networkidle" });
    await page.screenshot({ path: "/tmp/verdo-overview.png", fullPage: true });

    await page.goto("/batches?status=available", { waitUntil: "networkidle" });
    await page.screenshot({ path: "/tmp/verdo-batches.png", fullPage: true });

    await page.goto("/approvals", { waitUntil: "networkidle" });
    await page.screenshot({ path: "/tmp/verdo-approvals.png", fullPage: true });

    await page.goto("/evidence/EV-101", { waitUntil: "networkidle" });
    await page.screenshot({ path: "/tmp/verdo-evidence.png", fullPage: true });
  });
});
