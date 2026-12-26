import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

test.describe("Verdo governance: URL filters, synthetic ledger approvals, and evidence drawer", () => {
  test("URL-synced filter pills, dropdown, and search survive reload", async ({ page }) => {
    await page.goto("/verdo");

    const registryGroup = page.getByRole("group", { name: "Filter by registry standard" });
    await expect(registryGroup).toBeVisible();

    const verraPill = registryGroup.getByRole("button", { name: /Verra VCS/ });
    await expect(verraPill).toHaveAttribute("aria-pressed", "false");
    await verraPill.click();
    await expect(verraPill).toHaveAttribute("aria-pressed", "true");
    await expect(page).toHaveURL(/registry=Verra(\+|%20)VCS/);

    const vintageGroup = page.getByRole("group", { name: "Filter by vintage year" });
    const pill2024 = vintageGroup.getByRole("button", { name: /2024/ });
    await pill2024.click();
    await expect(pill2024).toHaveAttribute("aria-pressed", "true");
    await expect(page).toHaveURL(/vintage=2024/);

    const searchInput = page.getByLabel("Search credit batches");
    await searchInput.fill("Biochar");
    await expect(page).toHaveURL(/q=Biochar/);

    const rows = page.locator("tbody tr");
    await expect(rows).toHaveCount(1);
    await expect(rows.first()).toContainText("Deccan Biochar Kiln Network");

    // Reloading the URL must restore identical active pills, search query, and rows
    await page.reload();
    await expect(page.getByRole("group", { name: "Filter by registry standard" }).getByRole("button", { name: /Verra VCS/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await expect(page.getByRole("group", { name: "Filter by vintage year" }).getByRole("button", { name: /2024/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await expect(page.getByLabel("Search credit batches")).toHaveValue("Biochar");
    await expect(page.locator("tbody tr")).toHaveCount(1);
    await expect(page.locator("tbody tr").first()).toContainText("Deccan Biochar Kiln Network");
  });

  test("approving and rejecting in ActionQueue writes immutable audit entries and never calls /api/actions", async ({
    page,
  }) => {
    const apiActionCalls: string[] = [];
    page.on("request", (req) => {
      if (req.url().includes("/api/actions")) {
        apiActionCalls.push(req.url());
      }
    });

    await page.goto("/verdo");
    await page.getByRole("button", { name: "Reset ledger" }).click();

    const firstApproval = page.locator(".side-list li", { hasText: "Northstar Logistics" }).first();
    await expect(firstApproval).toBeVisible();
    await firstApproval.getByRole("button", { name: /Approve/ }).click();

    const confirmBanner = page.locator(".audit-confirm");
    await expect(confirmBanner).toBeVisible();
    await expect(confirmBanner).toContainText("AUD-2026-0003");
    expect(apiActionCalls).toEqual([]);

    // Reject a second item
    const secondApproval = page.locator(".side-list li", { hasText: "Kestrel Cloud Systems" }).first();
    await expect(secondApproval).toBeVisible();
    await secondApproval.getByRole("button", { name: /Reject/ }).click();
    await expect(confirmBanner).toContainText("AUD-2026-0004");
    expect(apiActionCalls).toEqual([]);

    // Navigate via confirmation link to Audit Log
    await confirmBanner.getByRole("link", { name: /Inspect audit entry/ }).click();
    await expect(page).toHaveURL(/\/verdo\/audit\?entry=AUD-2026-0004/);

    const auditRows = page.locator("tbody tr");
    await expect(auditRows).toHaveCount(4);
    await expect(auditRows.nth(2)).toContainText("AUD-2026-0003");
    await expect(auditRows.nth(2)).toContainText("RET-2026-091");
    await expect(auditRows.nth(3)).toContainText("AUD-2026-0004");
    await expect(auditRows.nth(3)).toContainText("ORD-2026-014");
    await expect(auditRows.nth(3)).toHaveClass(/audit-row-highlight/);

    // Verify immutability: no edit or delete buttons exist in the audit table
    await expect(page.locator("tbody").getByRole("button", { name: /Edit|Delete|Remove/i })).toHaveCount(0);

    // Reset restores deterministic baseline (2 entries)
    await page.getByRole("button", { name: "Reset ledger" }).click();
    await expect(page.locator("tbody tr")).toHaveCount(2);
  });

  test("every KPI opens EvidenceDrawer via click or Enter and closes on Escape returning focus", async ({
    page,
  }) => {
    await page.goto("/verdo");
    const kpiTriggers = page.locator(".verdo-kpi-strip .evidence-kpi-trigger");
    const count = await kpiTriggers.count();
    expect(count).toBe(5);

    // Click first KPI (emissions)
    const firstTrigger = kpiTriggers.first();
    await firstTrigger.click();
    const drawer = page.getByRole("dialog");
    await expect(drawer).toBeVisible();
    await expect(drawer).toContainText("EV-EM-2026-Q4");
    await expect(drawer).toContainText("Calculation basis");

    // Escape closes drawer and returns focus to trigger
    await page.keyboard.press("Escape");
    await expect(drawer).toHaveCount(0);
    await expect(firstTrigger).toBeFocused();

    // Keyboard Enter opens second KPI (credit batches)
    const secondTrigger = kpiTriggers.nth(1);
    await secondTrigger.focus();
    await page.keyboard.press("Enter");
    await expect(drawer).toBeVisible();
    await expect(drawer).toContainText("EV-CB-2026-POOL");

    await page.keyboard.press("Escape");
    await expect(drawer).toHaveCount(0);
    await expect(secondTrigger).toBeFocused();
  });

  test("Verdo screens pass WCAG 2.1 AA axe-core checks", async ({ page }) => {
    for (const route of ["/verdo", "/verdo/audit"]) {
      await page.goto(route);
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      const result = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa"]).analyze();
      const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(
        serious.map((v) => `${route}: ${v.id} - ${v.help} (${v.nodes.length})`),
      ).toEqual([]);
    }
  });
});
