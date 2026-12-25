import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

/** Automated WCAG 2.1/2.2 A/AA scan of the main screens. Fails on serious or critical violations. */
const PAGES = ["/", "/review", "/dependencies", "/commitments", "/calls", "/brief", "/team"];

const AUTHENTICATED_STATIC_ROUTES: { path: string; expectedTitle: string }[] = [
  { path: "/", expectedTitle: "Today | Standly" },
  { path: "/review", expectedTitle: "Review | Standly" },
  { path: "/dependencies", expectedTitle: "Blockers & Dependencies | Standly" },
  { path: "/commitments", expectedTitle: "Commitments | Standly" },
  { path: "/calls", expectedTitle: "Calls | Standly" },
  { path: "/team", expectedTitle: "Team | Standly" },
  { path: "/brief", expectedTitle: "Daily Brief | Standly" },
  { path: "/ask", expectedTitle: "Ask | Standly" },
  { path: "/me", expectedTitle: "My Standup | Standly" },
  { path: "/executive", expectedTitle: "Executive Overview | Standly" },
  { path: "/access", expectedTitle: "Roles & Access | Standly" },
  { path: "/accounts", expectedTitle: "Accounts | Standly" },
  { path: "/integrations", expectedTitle: "Integrations | Standly" },
];

test.describe("accessibility", () => {
  test("login route has descriptive title and working skip link", async ({ page }) => {
    await page.goto("/login");
    await expect(page).toHaveTitle("Sign In | Standly");

    await page.keyboard.press("Tab");
    const skipLink = page.locator("a.skip-link");
    await expect(skipLink).toBeFocused();
    await expect(skipLink).toHaveText("Skip to main content");
    const box = await skipLink.boundingBox();
    expect(box).not.toBeNull();
    expect(box!.y).toBeGreaterThanOrEqual(0);

    await page.keyboard.press("Enter");
    await expect(page.locator("#main-content")).toBeFocused();
  });

  test.describe("authenticated routes", () => {
    test.beforeEach(async ({ page }) => {
      await page.goto("/login");
      await page.getByRole("button", { name: /Vikramaditya Bose/ }).click();
      await page.getByRole("button", { name: "Sign in" }).click();
      await page.waitForURL((u) => !u.pathname.startsWith("/login"));
    });

    for (const path of PAGES) {
      test(`no serious violations on ${path}`, async ({ page }) => {
        await page.goto(path);
        const result = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa"]).analyze();
        const serious = result.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
        expect(serious.map((v) => `${v.id}: ${v.help} (${v.nodes.length})`)).toEqual([]);
      });
    }

    test("all audited routes have unique descriptive titles and a skip link", async ({ page }) => {
      const titles = new Set<string>(["Sign In | Standly"]);

      for (const route of AUTHENTICATED_STATIC_ROUTES) {
        await page.goto(route.path);
        await expect(page).toHaveTitle(route.expectedTitle);
        titles.add(await page.title());

        const skipLink = page.locator("body > a.skip-link[href='#main-content']");
        await expect(skipLink).toHaveCount(1);
        await expect(page.locator("main#main-content")).toHaveAttribute("tabindex", "-1");
      }

      // Dynamic call detail route
      await page.goto("/calls");
      const firstCallHref = await page.locator("a[href^='/calls/']").first().getAttribute("href");
      expect(firstCallHref).toBeTruthy();
      await page.goto(firstCallHref!);
      const callTitle = await page.title();
      expect(callTitle).toMatch(/^Call #\d+ — .+ \| Standly$/);
      titles.add(callTitle);
      await expect(page.locator("body > a.skip-link[href='#main-content']")).toHaveCount(1);

      // Dynamic item detail route
      await page.goto("/");
      const firstItemHref = await page.locator("a[href^='/items/']").first().getAttribute("href");
      expect(firstItemHref).toBeTruthy();
      await page.goto(firstItemHref!);
      const itemTitle = await page.title();
      expect(itemTitle).toMatch(/^.+ \| Standly$/);
      expect(itemTitle).not.toBe("Standly");
      titles.add(itemTitle);
      await expect(page.locator("body > a.skip-link[href='#main-content']")).toHaveCount(1);

      // 1 login + 13 authenticated static + 2 dynamic = 16 distinct titles
      expect(titles.size).toBe(AUTHENTICATED_STATIC_ROUTES.length + 3);
    });

    test("skip link appears above sticky header on Tab and moves focus to main content", async ({ page }) => {
      await page.goto("/");
      await page.keyboard.press("Tab");
      const skipLink = page.locator("a.skip-link");
      await expect(skipLink).toBeFocused();

      const { skipZ, headerZ, skipBox } = await page.evaluate(() => {
        const skip = document.querySelector("a.skip-link") as HTMLElement;
        const header = document.querySelector(".topbar") as HTMLElement;
        return {
          skipZ: Number(getComputedStyle(skip).zIndex),
          headerZ: Number(getComputedStyle(header).zIndex),
          skipBox: skip.getBoundingClientRect(),
        };
      });
      expect(skipZ).toBeGreaterThan(headerZ);
      expect(skipBox.top).toBeGreaterThanOrEqual(0);
      expect(skipBox.height).toBeGreaterThan(20);

      await page.keyboard.press("Enter");
      await expect(page.locator("#main-content")).toBeFocused();
    });

    test("backward keyboard tabbing does not obscure focused elements behind sticky topbar", async ({ page }) => {
      await page.setViewportSize({ width: 1280, height: 700 });
      await page.goto("/commitments");

      const scrollPaddingTop = await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop));
      expect(scrollPaddingTop).toBeGreaterThanOrEqual(72);

      // Scroll to bottom and focus the last interactive element inside main
      await page.evaluate(() => {
        window.scrollTo(0, document.body.scrollHeight);
        const focusables = Array.from(
          document.querySelectorAll<HTMLElement>("#main-content a[href], #main-content button:not([disabled]), #main-content input:not([disabled])"),
        );
        focusables[focusables.length - 1]?.focus();
      });

      // Shift+Tab backward up the page and verify no focused element in main is hidden behind .topbar
      for (let i = 0; i < 12; i++) {
        await page.keyboard.press("Shift+Tab");
        const check = await page.evaluate(() => {
          const el = document.activeElement as HTMLElement | null;
          const main = document.getElementById("main-content");
          const topbar = document.querySelector(".topbar");
          if (!el || !main || !topbar || !main.contains(el)) return { inMain: false, obscured: false };
          const r = el.getBoundingClientRect();
          const h = topbar.getBoundingClientRect();
          // Obscured if element's entire vertical span is above or under the sticky header bottom
          const completelyHidden = r.bottom <= h.bottom;
          return { inMain: true, obscured: completelyHidden };
        });
        if (check.inMain) {
          expect(check.obscured).toBe(false);
        }
      }
    });

    test("mobile navigation drawer closes on Escape and restores focus to menu button", async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 844 });
      await page.goto("/");

      const menuBtn = page.locator("button.menu-btn");
      await expect(menuBtn).toBeVisible();
      await expect(menuBtn).toHaveAttribute("aria-expanded", "false");

      await menuBtn.click();
      await expect(menuBtn).toHaveAttribute("aria-expanded", "true");
      await expect(page.locator("#primary-nav")).toBeVisible();

      // Move focus inside the drawer, then press Escape
      await page.keyboard.press("Tab");
      await page.keyboard.press("Escape");

      await expect(menuBtn).toHaveAttribute("aria-expanded", "false");
      await expect(page.locator("header.topbar")).toHaveAttribute("data-menu", "closed");
      await expect(menuBtn).toBeFocused();
    });
  });
});
