// QA screenshots of the live OpenSlave UI at http://127.0.0.1:7452
//   node qa/screenshot.mjs [outDir=qa/shots]
import { chromium } from "playwright-core";
import fs from "node:fs";
import path from "node:path";

const outDir = process.argv[2] || "qa/shots";
fs.mkdirSync(outDir, { recursive: true });
const URL = "http://127.0.0.1:7452/";
const CHROME = "C:/Program Files/Google/Chrome/Application/chrome.exe";

const browser = await chromium.launch({ executablePath: CHROME, headless: true });
const errors = [];

async function shot(page, name) {
  await page.screenshot({ path: path.join(outDir, name), fullPage: false });
  console.log("shot", name);
}

async function waitIdle(page, timeout = 20000) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const gen = await page.evaluate(async () => {
      const r = await fetch("/api/state");
      return (await r.json()).status.generating;
    });
    if (!gen) return;
    await page.waitForTimeout(150);
  }
}

// Start from a clean history.
await fetch(URL + "api/messages", { method: "DELETE" });

// The server treats origins from Tauri or localhost as "desktop"; a browser here
// must present itself the same way so settings are editable in the web screenshots.
// (send an Origin matching the page's own origin so the server sees an allowed requester)
const LOCAL = { origin: "http://127.0.0.1:7452" };

// ---------------- Desktop (web view, 430x760) ----------------
const ctx = await browser.newContext({ viewport: { width: 430, height: 760 }, deviceScaleFactor: 2, extraHTTPHeaders: LOCAL });
const page = await ctx.newPage();
page.on("console", (m) => m.type() === "error" && errors.push("console: " + m.text()));
page.on("pageerror", (e) => errors.push("pageerror: " + e.message));
await page.goto(URL, { waitUntil: "networkidle" });
await page.waitForTimeout(600);
await shot(page, "01-empty.png");

// Expand composer
await page.click(".plus");
await page.waitForTimeout(550);
await shot(page, "02-composer-expanded.png");
await page.click(".plus");
await page.waitForTimeout(300);

// Send a message and capture Sent, then streaming, then Seen
const input = page.locator(".composer-input");
await input.fill("Hello KitKat, who are you?");
await page.keyboard.press("Enter");
await page.waitForTimeout(500);
await shot(page, "03-sent.png");
// wait until a couple of tokens have streamed in, then capture
const t0 = Date.now();
while (Date.now() - t0 < 15000) {
  const len = await page.evaluate(() => document.querySelector(".agent-card")?.textContent?.length ?? 0);
  if (len > 30) break;
  await page.waitForTimeout(40);
}
await shot(page, "04-streaming.png");
await waitIdle(page);
await page.waitForTimeout(700);
await shot(page, "05-seen.png");

// A second message: screen intent triggers tool activity
await input.fill("What's on my screen right now?");
await page.keyboard.press("Enter");
{
  const t1 = Date.now();
  while (Date.now() - t1 < 15000) {
    const chips = await page.evaluate(() => document.querySelectorAll(".activity-chip").length);
    if (chips > 0) break;
    await page.waitForTimeout(60);
  }
}
await page.waitForTimeout(250);
await shot(page, "06-tool.png");
await waitIdle(page);
await page.waitForTimeout(500);

// Payment confirmation
await input.fill("Please pay the Acme invoice");
await page.keyboard.press("Enter");
await page.waitForSelector(".confirm-yes", { timeout: 15000 });
await page.waitForTimeout(600);
await shot(page, "07-payment-confirm.png");
await page.locator(".confirm-yes").click();
await waitIdle(page);
await page.waitForTimeout(700);
await shot(page, "08-after-yes.png");

// Rename the agent inline: click name, type, Enter
await page.click(".agent-name");
await page.waitForTimeout(300);
await shot(page, "08b-rename.png");
await page.keyboard.type("Pixel");
await page.keyboard.press("Enter");
await page.waitForTimeout(500);
await page.click(".agent-name");
await page.keyboard.type("KitKat");
await page.keyboard.press("Enter");
await page.waitForTimeout(400);

// Settings panel
await page.click(".gear");
await page.waitForTimeout(900);
await shot(page, "09-settings.png");
await page.locator(".settings-body").evaluate((el) => el.scrollTo(0, el.scrollHeight));
await page.waitForTimeout(400);
await shot(page, "10-settings-bottom.png");
await page.locator(".settings-body").evaluate((el) => el.scrollTo(0, 0));
await page.waitForTimeout(200);

// Open model combobox
await page.locator(".combo-input").click();
await page.waitForTimeout(450);
await shot(page, "11-combobox.png");
await page.locator(".combo-input").fill("claude");
await page.waitForTimeout(350);
await shot(page, "11b-combobox-filter.png");
await page.locator(".combo-input").fill("");
await page.locator(".combo-input").press("Escape");
await page.waitForTimeout(300);

// Settings search (while the panel is still open)
await page.waitForSelector(".search-input");
await page.waitForTimeout(600);
await page.locator(".search-input").fill("qr");
await page.waitForTimeout(500);
await shot(page, "14-settings-search.png");
await page.locator(".search-input").fill("");
await page.waitForTimeout(300);

// Dark mode snap: the panel stays open, the theme flips instantly
const toggle = page.locator(".snap-toggle");
if (await toggle.count()) {
  await toggle.click();
  await page.waitForTimeout(600);
  await shot(page, "12-settings-dark.png");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(700);
  await shot(page, "13-dark-chat.png");
  // back to light
  await page.click(".gear");
  await page.waitForTimeout(700);
  await page.locator(".snap-toggle").click();
  await page.waitForTimeout(400);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(500);
}
await ctx.close();

// ---------------- Mobile (390x844) ----------------
const mctx = await browser.newContext({
  viewport: { width: 390, height: 844 },
  deviceScaleFactor: 2,
  isMobile: true,
  hasTouch: true,
  extraHTTPHeaders: LOCAL,
  userAgent:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1",
});
const m = await mctx.newPage();
m.on("pageerror", (e) => errors.push("mobile pageerror: " + e.message));
await m.goto(URL, { waitUntil: "networkidle" });
await m.waitForTimeout(800);
await shot(m, "15-mobile-chat.png");
await m.click(".plus");
await m.waitForTimeout(550);
await shot(m, "16-mobile-composer.png");
await m.click(".plus");
await m.waitForTimeout(300);
await m.click(".gear");
await m.waitForTimeout(900);
await shot(m, "17-mobile-settings.png");
await mctx.close();

await browser.close();
console.log("errors:", errors.length ? errors : "none");
