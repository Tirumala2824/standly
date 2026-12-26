import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

const WCAG_TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"];

test.describe("Verdo shared state primitives and route boundaries", () => {
  test("not-found route renders Verdo 404 recovery with zero Standly copy and passes axe", async ({ page }) => {
    const response = await page.goto("/missing-verdo-ledger-record");
    expect(response?.status()).toBe(404);

    const panel = page.locator("section[aria-label='Ledger record not found']");
    await expect(panel).toBeVisible();
    await expect(panel).toContainText("Ledger record or view not found");
    await expect(panel).not.toContainText(/Standly|standup|the brief/i);

    const overviewLink = panel.getByRole("link", { name: /Back to Verdo overview/i });
    await expect(overviewLink).toHaveAttribute("href", "/");

    const result = await new AxeBuilder({ page }).withTags(WCAG_TAGS).analyze();
    const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
  });

  test("loading skeleton announces status via ARIA live region with zero Standly copy and passes axe", async ({
    page,
  }) => {
    await page.goto("/state-primitives?preview=loading");

    const skeleton = page.getByRole("status", { name: "Loading" });
    await expect(skeleton).toBeVisible();
    await expect(skeleton).toHaveAttribute("aria-live", "polite");
    await expect(skeleton).toHaveAttribute("aria-atomic", "true");
    await expect(skeleton).toHaveAttribute("aria-busy", "true");
    await expect(skeleton).toContainText("Loading Verdo credit batches");
    await expect(skeleton).not.toContainText(/Standly|standup brief/i);

    const result = await new AxeBuilder({ page }).withTags(WCAG_TAGS).analyze();
    const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
  });

  test("empty-filter recovery shows Verdo empty state and clears URL query params on reset", async ({ page }) => {
    await page.goto("/state-primitives?status=verified&query=no-match-batch");

    const emptyState = page.locator(".verdo-empty-state");
    await expect(emptyState).toBeVisible();
    await expect(emptyState).toContainText("No credit batches match these filters");

    const liveStatus = emptyState.locator('[role="status"][aria-live="polite"][aria-atomic="true"]');
    await expect(liveStatus).toContainText("No credit batches match these filters");

    const result = await new AxeBuilder({ page }).withTags(WCAG_TAGS).analyze();
    const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);

    const resetBtn = emptyState.getByRole("button", { name: "Reset filters" });
    await resetBtn.focus();
    await expect(resetBtn).toBeFocused();
    await page.keyboard.press("Enter");

    await page.waitForURL((u) => u.pathname === "/state-primitives" && u.search === "");
    await expect(page.locator("tbody tr")).toHaveCount(3);
  });

  test("detail drawer moves focus inside, traps Tab navigation, closes on Escape, and restores trigger focus", async ({
    page,
  }) => {
    await page.goto("/state-primitives");

    const inspectBtn = page.getByRole("button", { name: "Inspect evidence" }).first();
    await inspectBtn.focus();
    await expect(inspectBtn).toBeFocused();
    await page.keyboard.press("Enter");

    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await expect(dialog).toHaveAttribute("aria-modal", "true");

    // Focus moved inside the drawer (close button first).
    const closeBtn = dialog.getByRole("button", { name: /^Close / });
    await expect(closeBtn).toBeFocused();

    // Verify axe-core passes while drawer is open.
    const result = await new AxeBuilder({ page }).withTags(WCAG_TAGS).analyze();
    const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);

    // Tab forward multiple times and verify focus never leaves the drawer.
    for (let i = 0; i < 8; i++) {
      await page.keyboard.press("Tab");
      const inside = await dialog.evaluate((el) => el.contains(document.activeElement));
      expect(inside).toBe(true);
    }

    // Shift+Tab backward and verify focus wraps and stays inside the drawer.
    for (let i = 0; i < 5; i++) {
      await page.keyboard.press("Shift+Tab");
      const inside = await dialog.evaluate((el) => el.contains(document.activeElement));
      expect(inside).toBe(true);
    }

    // Escape closes the drawer and restores focus to the trigger button.
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(inspectBtn).toBeFocused();
  });

  test("approval bar traps confirmation focus, cancels on Escape, announces outcome, and passes axe", async ({
    page,
  }) => {
    await page.goto("/state-primitives");

    const approvalSection = page.locator("section[aria-labelledby='approval-demo-h']");
    const approveBtn = approvalSection.getByRole("button", { name: "Approve batch" });
    await approveBtn.focus();
    await page.keyboard.press("Enter");

    const confirmDialog = approvalSection.getByRole("dialog", { name: /Confirm Approve batch/i });
    await expect(confirmDialog).toBeVisible();

    const confirmBtn = confirmDialog.getByRole("button", { name: "Confirm approval" });
    const cancelBtn = confirmDialog.getByRole("button", { name: "Cancel" });
    await expect(confirmBtn).toBeFocused();

    // Tab cycles strictly between confirm and cancel buttons.
    await page.keyboard.press("Tab");
    await expect(cancelBtn).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(confirmBtn).toBeFocused();

    // Escape cancels confirmation and restores focus to Approve batch.
    await page.keyboard.press("Escape");
    await expect(confirmDialog).toHaveCount(0);
    await expect(approveBtn).toBeFocused();

    const liveStatus = approvalSection.locator('[role="status"][aria-live="polite"][aria-atomic="true"]');
    await expect(liveStatus).toContainText("Cancelled approve batch");

    // Re-open and confirm approval via keyboard.
    await page.keyboard.press("Enter");
    await expect(confirmBtn).toBeFocused();
    await page.keyboard.press("Enter");

    await expect(confirmDialog).toHaveCount(0);
    await expect(liveStatus).toContainText("Approval recorded");

    const result = await new AxeBuilder({ page }).withTags(WCAG_TAGS).analyze();
    const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
  });

  test("sub-route error boundary renders Verdo alert without blocking root navigation chrome", async ({ page }) => {
    await page.goto("/state-primitives?fail=1");

    // Root navigation header remains rendered and interactive.
    await expect(page.locator("header.topbar")).toBeVisible();

    const errorPanel = page.getByRole("alert", { name: /Credit batch ledger error/i });
    await expect(errorPanel).toBeVisible();
    await expect(errorPanel).toContainText("Could not load credit batch ledger");
    await expect(errorPanel).not.toContainText(/Standly|standup|the brief/i);
    await expect(errorPanel.getByRole("button", { name: "Try again" })).toBeVisible();
    await expect(errorPanel.getByRole("link", { name: /Back to Verdo overview/i })).toHaveAttribute("href", "/");

    const result = await new AxeBuilder({ page }).withTags(WCAG_TAGS).analyze();
    const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
  });
});
