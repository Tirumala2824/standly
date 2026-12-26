import { expect, test, type Page } from "@playwright/test";

const OPERATIONAL_STATIC_ROUTES = [
  "/",
  "/review",
  "/dependencies",
  "/commitments",
  "/calls",
  "/team",
  "/integrations",
  "/accounts",
  "/access",
];

const EXCLUDED_AUTHENTICATED_ROUTES = ["/executive", "/brief", "/ask", "/me"];

async function signInAs(page: Page, name: string) {
  await page.context().clearCookies();
  await page.goto("/login");
  await page.getByRole("button", { name: new RegExp(name) }).click();
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL((u) => !u.pathname.startsWith("/login"));
}

test.describe("scoped operational shell and collapsible panels", () => {
  test("login route stays in editorial 1280px layout with no collapsible toggles", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/login");

    await expect(page.locator(".ops-shell")).toHaveCount(0);
    await expect(page.locator(".panel-toggle-btn")).toHaveCount(0);
    const maxW = await page.evaluate(() => getComputedStyle(document.body).getPropertyValue("--max-w").trim());
    expect(maxW).toBe("1280px");
  });

  test.describe("authenticated operational vs excluded routes", () => {
    test.beforeEach(async ({ page }) => {
      await signInAs(page, "Meenakshi Rao");
    });

    test("all 11 operational routes apply .ops-shell, 1600px cap, and collapsible panels", async ({ page }) => {
      await page.setViewportSize({ width: 1440, height: 900 });

      for (const route of OPERATIONAL_STATIC_ROUTES) {
        await page.goto(route, { waitUntil: "networkidle" });
        await expect(page.locator(".ops-shell"), `${route} should mount .ops-shell`).toHaveCount(1);
        const maxW = await page.evaluate(() => getComputedStyle(document.body).getPropertyValue("--max-w").trim());
        expect(maxW, `${route} should widen --max-w to 1600px`).toBe("1600px");

        const panels = page.locator(".ops-shell section.panel");
        const panelCount = await panels.count();
        expect(panelCount, `${route} should render at least one operational panel`).toBeGreaterThan(0);

        for (let i = 0; i < panelCount; i++) {
          const panel = panels.nth(i);
          const toggle = panel.locator("> .panel-head .panel-toggle-btn");
          await expect(toggle, `${route} panel #${i} should have a collapse toggle`).toHaveCount(1);
          await expect(toggle).toHaveAttribute("aria-expanded", "true");
          const controls = await toggle.getAttribute("aria-controls");
          expect(controls).toBeTruthy();
          await expect(panel.locator(`#${controls}`)).toHaveCount(1);
          const ariaLabel = await toggle.getAttribute("aria-label");
          expect(ariaLabel).toMatch(/^Collapse /);
        }
      }

      // Dynamic /calls/[id]
      await page.goto("/calls", { waitUntil: "networkidle" });
      const firstCallHref = await page.locator("a[href^='/calls/']").first().getAttribute("href");
      expect(firstCallHref).toBeTruthy();
      await page.goto(firstCallHref!, { waitUntil: "networkidle" });
      await expect(page.locator(".ops-shell")).toHaveCount(1);
      const callPanels = await page.locator(".ops-shell section.panel").count();
      expect(callPanels).toBeGreaterThanOrEqual(3);
      expect(await page.locator(".ops-shell section.panel > .panel-head .panel-toggle-btn").count()).toBe(callPanels);

      // Dynamic /items/[id]
      await page.goto("/", { waitUntil: "networkidle" });
      const firstItemHref = await page.locator("a[href^='/items/']").first().getAttribute("href");
      expect(firstItemHref).toBeTruthy();
      await page.goto(firstItemHref!, { waitUntil: "networkidle" });
      await expect(page.locator(".ops-shell")).toHaveCount(1);
      const itemPanels = await page.locator(".ops-shell section.panel").count();
      expect(itemPanels).toBeGreaterThanOrEqual(3);
      expect(await page.locator(".ops-shell section.panel > .panel-head .panel-toggle-btn").count()).toBe(itemPanels);
    });

    test("excluded routes keep unchanged editorial 1280px layout with zero collapsible toggles", async ({ page }) => {
      await page.setViewportSize({ width: 1440, height: 900 });

      for (const route of EXCLUDED_AUTHENTICATED_ROUTES) {
        await page.goto(route, { waitUntil: "networkidle" });
        await expect(page.locator(".ops-shell"), `${route} must not mount .ops-shell`).toHaveCount(0);
        await expect(page.locator(".panel-toggle-btn"), `${route} must not render collapse toggles`).toHaveCount(0);
        const maxW = await page.evaluate(() => getComputedStyle(document.body).getPropertyValue("--max-w").trim());
        expect(maxW, `${route} must retain 1280px cap`).toBe("1280px");
      }
    });

    test("1280x800 dashboard renders 3-column grid without wrapping or clipping topbar user area", async ({ page }) => {
      await page.setViewportSize({ width: 1280, height: 800 });
      await page.goto("/", { waitUntil: "networkidle" });

      const metrics = await page.evaluate(() => {
        const grid = document.querySelector(".ops-shell .dash-grid--3") as HTMLElement | null;
        const user = document.querySelector(".topbar-user") as HTMLElement | null;
        const name = document.querySelector(".topbar-name") as HTMLElement | null;
        const topbar = document.querySelector(".topbar-inner") as HTMLElement | null;
        const cols = grid ? getComputedStyle(grid).gridTemplateColumns.split(" ").filter(Boolean).length : 0;
        const userRect = user?.getBoundingClientRect();
        const nameRect = name?.getBoundingClientRect();
        const topbarRect = topbar?.getBoundingClientRect();
        return {
          cols,
          topbarHeight: topbarRect?.height ?? 0,
          userRight: userRect?.right ?? 0,
          viewportWidth: window.innerWidth,
          nameHeight: nameRect?.height ?? 0,
          horizontalOverflow: document.documentElement.scrollWidth > window.innerWidth,
        };
      });

      expect(metrics.cols).toBe(3);
      expect(metrics.topbarHeight).toBeLessThanOrEqual(48);
      expect(metrics.userRight).toBeLessThanOrEqual(metrics.viewportWidth + 1);
      expect(metrics.nameHeight).toBeLessThanOrEqual(24);
      expect(metrics.horizontalOverflow).toBe(false);
    });

    test("collapsing a panel hides body, keeps title and count, persists across reload, and respects reduced motion", async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1280, height: 800 });
      await page.goto("/", { waitUntil: "networkidle" });

      const panel = page.locator('section.panel[data-panel-id="timeline"]');
      const toggle = panel.locator(".panel-toggle-btn");
      const controlsId = await toggle.getAttribute("aria-controls");
      expect(controlsId).toBeTruthy();
      const body = panel.locator(`#${controlsId}`);

      // Default expanded
      await expect(toggle).toHaveAttribute("aria-expanded", "true");
      await expect(body).toBeVisible();

      // Target size >= 24x24px
      const box = await toggle.boundingBox();
      expect(box).not.toBeNull();
      expect(box!.width).toBeGreaterThanOrEqual(24);
      expect(box!.height).toBeGreaterThanOrEqual(24);

      // Visible focus outline on keyboard focus
      await toggle.focus();
      await page.keyboard.press("Shift+Tab");
      await page.keyboard.press("Tab");
      await expect(toggle).toBeFocused();
      const outlineStyle = await toggle.evaluate((el) => getComputedStyle(el).outlineStyle);
      expect(outlineStyle).not.toBe("none");

      // Collapse panel
      await toggle.click();
      await expect(toggle).toHaveAttribute("aria-expanded", "false");
      await expect(toggle).toHaveAttribute("aria-label", "Expand Today's timeline");
      await expect(body).toBeHidden();
      await expect(panel.locator("h2")).toBeVisible();
      await expect(panel.locator(".count")).toBeVisible();

      // Reload and verify persistence
      await page.reload({ waitUntil: "networkidle" });
      await expect(panel.locator(".panel-toggle-btn")).toHaveAttribute("aria-expanded", "false");
      await expect(panel.locator(".collapsible-body")).toBeHidden();

      // Expand back
      await panel.locator(".panel-toggle-btn").click();
      await expect(panel.locator(".panel-toggle-btn")).toHaveAttribute("aria-expanded", "true");
      await expect(panel.locator(".collapsible-body")).toBeVisible();

      // Reduced motion disables chevron transition
      await page.emulateMedia({ reducedMotion: "reduce" });
      const transitionProp = await panel
        .locator(".panel-toggle-chevron")
        .evaluate((el) => getComputedStyle(el).transitionProperty);
      expect(transitionProp).toBe("none");
    });
  });
});
