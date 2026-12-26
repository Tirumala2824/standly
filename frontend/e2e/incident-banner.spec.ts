import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

async function signInAs(page: Page, name: string) {
  await page.context().clearCookies();
  await page.goto("/login");
  await page.getByRole("button", { name: new RegExp(name) }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("sticky incident banner", () => {
  test("pins below topbar on Today, announces via role=alert, jumps with focus, and supports session dismiss", async ({
    page,
  }) => {
    await signInAs(page, "Meenakshi Rao");
    await page.goto("/");

    const stickyWrap = page.locator(".incident-banner-sticky");
    const banner = page.locator(".incident-banner");
    await expect(banner).toBeVisible();
    await expect(banner).toHaveAttribute("role", "alert");
    await expect(banner).toHaveAttribute("aria-live", "assertive");
    await expect(banner).toHaveAttribute("data-severity", "critical");

    // ModeBanner remains intact with role="note"
    const modeBanner = page.locator(".mode-banner");
    await expect(modeBanner).toBeVisible();
    await expect(modeBanner).toHaveAttribute("role", "note");

    // Sticky positioning stays below topbar after scrolling
    const topbarBox = await page.locator(".topbar").boundingBox();
    expect(topbarBox).not.toBeNull();
    await page.evaluate(() => window.scrollTo(0, 700));
    await page.waitForTimeout(150);
    const stickyBox = await stickyWrap.boundingBox();
    expect(stickyBox).not.toBeNull();
    expect(stickyBox!.y).toBeGreaterThanOrEqual(topbarBox!.height - 2);
    expect(stickyBox!.y).toBeLessThanOrEqual(topbarBox!.height + 16);

    // Scroll back to top and verify jump link moves focus to target heading
    await page.evaluate(() => window.scrollTo(0, 0));
    const attentionLink = banner.locator('a[href="#attention-h"]');
    if ((await attentionLink.count()) > 0) {
      await attentionLink.click();
      await expect(page.locator("#attention-h")).toBeFocused();
    }

    // WCAG AA check on Today with IncidentBanner visible
    const axeResults = await new AxeBuilder({ page })
      .include(".incident-banner-sticky")
      .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
      .analyze();
    expect(axeResults.violations).toEqual([]);

    // Session-scoped dismiss hides banner across reloads in same session
    await page.evaluate(() => window.scrollTo(0, 0));
    await banner.getByRole("button", { name: /dismiss/i }).click();
    await expect(banner).toHaveCount(0);

    await page.reload();
    await expect(page.locator(".incident-banner")).toHaveCount(0);

    // Lowering the stored dismissed count simulates an incident count increase -> banner reappears
    await page.evaluate(() => {
      window.sessionStorage.setItem("standly:incident-dismissed:today", JSON.stringify({ count: 0 }));
    });
    await page.reload();
    await expect(page.locator(".incident-banner")).toBeVisible();
  });

  test("renders on Review and Blockers & Dependencies when urgent items exist", async ({ page }) => {
    await signInAs(page, "Meenakshi Rao");

    await page.goto("/review");
    const reviewBanner = page.locator(".incident-banner");
    await expect(reviewBanner).toBeVisible();
    await expect(reviewBanner).toHaveAttribute("role", "alert");

    await page.goto("/dependencies");
    const depsBanner = page.locator(".incident-banner");
    await expect(depsBanner).toBeVisible();
    await expect(depsBanner).toHaveAttribute("role", "alert");
  });

  test("renders nothing when zero urgent items exist on a quiet date", async ({ page }) => {
    await signInAs(page, "Meenakshi Rao");
    await page.goto("/?date=2025-01-01");
    await expect(page.locator(".incident-banner")).toHaveCount(0);
  });

  test("never renders on excluded routes (/brief, /executive, /commitments)", async ({ page }) => {
    await signInAs(page, "Meenakshi Rao");

    for (const route of ["/brief", "/executive", "/commitments"]) {
      await page.goto(route);
      await expect(page.locator(".incident-banner")).toHaveCount(0);
      await expect(page.locator(".incident-banner-sticky")).toHaveCount(0);
    }
  });
});
