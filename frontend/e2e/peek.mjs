// Ad-hoc screenshot helper: node e2e/peek.mjs <path> <out.png> [width] [email] [passcode]
import { chromium } from "@playwright/test";
const [, , path = "/", out = "../demo/output/peek.png", width = "1440", email = "em.platform@technova.example", pass = "mgr-eng"] = process.argv;
const base = process.env.STANDLY_WEB_URL ?? "http://localhost:3010";
const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage({ viewport: { width: Number(width), height: 900 }, deviceScaleFactor: 1 });
await page.goto(`${base}/login`);
await page.fill('input[type="email"]', email);
await page.fill('input[type="password"]', pass);
await page.click('button[type="submit"]');
await page.waitForURL((u) => !u.pathname.startsWith("/login"));
await page.goto(`${base}/${path.replace(/^\/+/, "")}`);
await page.waitForLoadState("networkidle");
await page.screenshot({ path: out, fullPage: true });
await browser.close();
console.log("saved", out);
