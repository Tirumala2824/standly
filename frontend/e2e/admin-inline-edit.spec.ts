import { expect, test, type Page } from "@playwright/test";

async function signInAsCto(page: Page) {
  await page.goto("/login");
  await page.getByRole("button", { name: /Meenakshi Rao/ }).click();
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

test.describe.serial("Admin inline editing and delete confirmations", () => {
  test.beforeAll(async ({ request, baseURL }) => {
    const login = await request.post(`${baseURL}/api/auth/login`, {
      data: { email: "cto@technova.example", passcode: "exec-cto" },
    });
    expect(login.ok()).toBeTruthy();
    const csrf = await extractCsrf(login);
    const reset = await request.post(`${baseURL}/api/demo/reset`, {
      headers: csrf ? { "X-CSRF-Token": csrf } : {},
    });
    expect(reset.ok()).toBeTruthy();
  });

  test("inline roster editing on /team updates employee and disables edit on directory-only rows", async ({ page }) => {
    await signInAsCto(page);
    await page.goto("/team");

    const dirOnlyRow = page.locator("tbody tr", { hasText: "Directory only" }).first();
    await expect(dirOnlyRow).toBeVisible();
    await expect(dirOnlyRow.getByRole("button", { name: "Edit" })).toBeDisabled();

    const rahulRow = page.locator("tbody tr", { hasText: "Rahul Mehta" }).first();
    await expect(rahulRow).toBeVisible();
    await rahulRow.getByRole("button", { name: "Edit" }).click();

    const editForm = page.getByRole("form", { name: "Edit Rahul Mehta" });
    await expect(editForm).toBeVisible();
    await expect(editForm.getByLabel("Name")).toHaveValue("Rahul Mehta");
    await expect(editForm.getByLabel("Window start")).toHaveValue("10:00");
    await expect(editForm.getByLabel("Window end")).toHaveValue("18:00");
    await expect(editForm.getByLabel("Consent to calls")).toBeChecked();

    await editForm.getByLabel("Role").fill("Staff Backend Engineer");
    await editForm.getByLabel("Window start").fill("09:30");
    await editForm.getByLabel("Window end").fill("17:30");
    await editForm.getByLabel("Consent to calls").uncheck();
    await editForm.getByRole("button", { name: "Save changes" }).click();

    await expect(page.getByRole("status").filter({ hasText: "Updated Rahul Mehta." })).toBeVisible();
    await expect(rahulRow).toContainText("Staff Backend Engineer");
    await expect(rahulRow).toContainText("No · 09:30–17:30");

    await page.reload();
    const reloadedRow = page.locator("tbody tr", { hasText: "Rahul Mehta" }).first();
    await expect(reloadedRow).toContainText("Staff Backend Engineer");
    await expect(reloadedRow).toContainText("No · 09:30–17:30");

    // Restore consent and window so subsequent tests see clean demo data.
    await reloadedRow.getByRole("button", { name: "Edit" }).click();
    const restoreForm = page.getByRole("form", { name: "Edit Rahul Mehta" });
    await restoreForm.getByLabel("Window start").fill("10:00");
    await restoreForm.getByLabel("Window end").fill("18:00");
    await restoreForm.getByLabel("Consent to calls").check();
    await restoreForm.getByRole("button", { name: "Save changes" }).click();
    await expect(reloadedRow).toContainText("Yes · 10:00–18:00");
  });

  test("inline connector config/secret editing and delete confirmation on /integrations", async ({ page }) => {
    await signInAsCto(page);
    await page.goto("/integrations");

    const addSection = page.locator("section.panel", { hasText: "Add connector" });
    await addSection.getByLabel("Connector type").selectOption("webhook");
    await addSection.getByLabel("Display name").fill("Alerts Hook");
    await addSection.getByLabel("Target URL").fill("https://example.com/hooks/v1");
    await addSection.getByLabel("HMAC Signing Secret (secret)").fill("hook-val-1");
    await addSection.getByRole("button", { name: "Save connector" }).click();

    const listSection = page.locator("section.panel", { hasText: "Configured connectors" });
    const row = listSection.locator("li", { hasText: "Alerts Hook" }).first();
    await expect(row).toBeVisible();
    await expect(row).toContainText("https://example.com/hooks/v1");
    await expect(row).toContainText("signing_secret=");

    // Edit config while leaving secret blank — existing secret must be preserved.
    await row.getByRole("button", { name: "Edit" }).click();
    const editForm = row.getByRole("form", { name: "Edit Alerts Hook" });
    await expect(editForm).toBeVisible();
    await editForm.getByLabel("Display name").fill("Alerts Hook Updated");
    await editForm.getByLabel("Target URL").fill("https://example.com/hooks/v2");
    await expect(editForm.getByLabel("HMAC Signing Secret (secret)")).toHaveValue("");
    await editForm.getByRole("button", { name: "Save changes" }).click();

    await expect(page.getByText("Updated connector Alerts Hook Updated.")).toBeVisible();
    const updatedRow = listSection.locator("li", { hasText: "Alerts Hook Updated" }).first();
    await expect(updatedRow).toContainText("https://example.com/hooks/v2");
    await expect(updatedRow).toContainText("signing_secret=");

    // Rotate secret explicitly.
    await updatedRow.getByRole("button", { name: "Edit" }).click();
    const rotateForm = updatedRow.getByRole("form", { name: "Edit Alerts Hook Updated" });
    await rotateForm.getByLabel("HMAC Signing Secret (secret)").fill("hook-val-2");
    await rotateForm.getByRole("button", { name: "Save changes" }).click();
    await expect(page.getByText("Updated connector Alerts Hook Updated.")).toBeVisible();
    await expect(updatedRow).toContainText("signing_secret=");

    // Cancel delete confirmation — connector must remain.
    await updatedRow.getByRole("button", { name: "Remove" }).click();
    const confirmGroup = updatedRow.getByRole("group", { name: "Confirm removal of Alerts Hook Updated" });
    await expect(confirmGroup).toBeVisible();
    await confirmGroup.getByRole("button", { name: "Cancel" }).click();
    await expect(confirmGroup).toHaveCount(0);
    await expect(updatedRow).toBeVisible();

    // Confirm delete — connector must be removed.
    await updatedRow.getByRole("button", { name: "Remove" }).click();
    await confirmGroup.getByRole("button", { name: "Confirm remove" }).click();
    await expect(page.getByText("Removed connector Alerts Hook Updated.")).toBeVisible();
    await expect(listSection.locator("li", { hasText: "Alerts Hook Updated" })).toHaveCount(0);
  });

  test("account deactivation requires inline confirmation and keeps self-deactivation disabled on /accounts", async ({ page }) => {
    await signInAsCto(page);
    await page.goto("/accounts");

    const accountsSection = page.locator("section.panel", { hasText: "All accounts" });
    const selfRow = accountsSection.locator("li", { hasText: "Meenakshi Rao" }).first();
    await expect(selfRow.getByRole("button", { name: "Deactivate" })).toBeDisabled();

    const targetRow = accountsSection.locator("li", { hasText: "Vikramaditya Bose" }).first();
    await expect(targetRow).toBeVisible();
    await expect(targetRow).toContainText("Active");

    // Cancel deactivation — account remains active.
    await targetRow.getByRole("button", { name: "Deactivate" }).click();
    const confirmGroup = targetRow.getByRole("group", { name: "Confirm deactivation of Vikramaditya Bose" });
    await expect(confirmGroup).toBeVisible();
    await confirmGroup.getByRole("button", { name: "Cancel" }).click();
    await expect(confirmGroup).toHaveCount(0);
    await expect(targetRow).toContainText("Active");

    // Confirm deactivation — account becomes deactivated, then reactivate to restore state.
    await targetRow.getByRole("button", { name: "Deactivate" }).click();
    await confirmGroup.getByRole("button", { name: "Confirm deactivate" }).click();
    await expect(page.getByText("Account deactivated and active sessions revoked.")).toBeVisible();
    await expect(targetRow).toContainText("Deactivated");

    await targetRow.getByRole("button", { name: "Reactivate" }).click();
    await expect(page.getByText("Account reactivated.")).toBeVisible();
    await expect(targetRow).toContainText("Active");
  });
});
