// Captures real high-DPI screenshots of the live Standly Next.js + FastAPI app
// using Chromium CDP over native Node 24 WebSocket. Zero extra npm packages needed.
//
// Starts an isolated FastAPI backend (temp SQLite DB seeded from seeds/seed.original.json
// + 1 simulated HMAC-signed webhook call in offline dry_run mode) and Next.js frontend,
// captures every storyboard scene + realtime conversation sequence, then shuts both down.

import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..", "..");
const BACKEND_DIR = path.join(REPO_ROOT, "backend");
const FRONTEND_DIR = path.join(REPO_ROOT, "frontend");
const SHOTS_DIR = path.join(__dirname, "shots");
fs.mkdirSync(SHOTS_DIR, { recursive: true });

const PYTHON = path.join(BACKEND_DIR, ".venv", "Scripts", "python.exe");
const CHROME = path.join(
  process.env.LOCALAPPDATA || "",
  "ms-playwright",
  "chromium_headless_shell-1255",
  "chrome-headless-shell-win64",
  "chrome-headless-shell.exe"
);

const API_PORT = 8017;
const NEXT_PORT = 3018;
const WEB_PORT = 3017;
const CDP_PORT = 9229;
const DEMO_DB = path.join(__dirname, "video_demo.db");
const WEBHOOK_SECRET = crypto.randomBytes(16).toString("hex");
const SEED_FILE = path.join(REPO_ROOT, "seeds", "seed.original.json");

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitForUrl(url, timeoutMs = 45000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const res = await fetch(url);
      if (res.ok || res.status === 307 || res.status === 302 || res.status === 401) {
        return res;
      }
    } catch {
      // retry
    }
    await sleep(300);
  }
  throw new Error(`Timed out waiting for ${url}`);
}

function seedIsolatedDb() {
  if (fs.existsSync(DEMO_DB)) fs.unlinkSync(DEMO_DB);
  const code = [
    "import sys, json, hmac, hashlib",
    "from pathlib import Path",
    "from dataclasses import replace",
    `sys.path.insert(0, ${JSON.stringify(BACKEND_DIR)})`,
    "from fastapi.testclient import TestClient",
    "from app import config, seed",
    "from app.main import create_app",
    "from app.services import rbac",
    `db = Path(${JSON.stringify(DEMO_DB)})`,
    `sf = Path(${JSON.stringify(SEED_FILE)})`,
    `secret = ${JSON.stringify(WEBHOOK_SECRET)}`,
    "config.settings = replace(config.settings, db_path=db, bolna_api_key=None, bolna_agent_id=None, bolna_from_number=None, bolna_webhook_secret=secret)",
    "seed.load(seed_file=sf, db_path=db)",
    "app = create_app()",
    "with TestClient(app) as c:",
    "    dir_acc = next(a for a in rbac.DEFAULT_ACCOUNTS if a[5]=='director')",
    "    c.post('/api/auth/login', json={'email': dir_acc[2], 'passcode': dir_acc[6]}).raise_for_status()",
    "    emp = c.post('/api/employees', json={'name': 'Karan Joshi', 'phone': '+910000000010', 'role': 'API Developer · Backend', 'consent': True, 'calling_window_start': '00:00', 'calling_window_end': '23:59'}).json()",
    "    mgr_acc = next(a for a in rbac.DEFAULT_ACCOUNTS if a[5]=='manager')",
    "    c.cookies.clear()",
    "    c.post('/api/auth/login', json={'email': mgr_acc[2], 'passcode': mgr_acc[6]}).raise_for_status()",
    "    call = c.post('/api/calls/initiate', json={'employee_id': emp['id']}).json()",
    "    transcript = ('agent: Morning Karan! What did you wrap up yesterday?\\n'",
    "                  'user: I completed the webhook retry middleware and idempotency guard.\\n'",
    "                  'agent: Nice! What are you planning to work on today?\\n'",
    "                  'user: I will ship integration tests by 2026-12-16.\\n'",
    "                  'agent: Any blockers slowing you down?\\n'",
    "                  'user: Waiting on staging Redis credentials from DevOps.')",
    "    payload = {'event_id': 'video-evt-001', 'execution_id': call['execution_id'], 'status': 'completed', 'transcript': transcript}",
    "    raw = json.dumps(payload).encode('utf-8')",
    "    sig = 'sha256=' + hmac.new(secret.encode(), raw, hashlib.sha256).hexdigest()",
    "    wr = c.post('/api/webhooks/bolna', content=raw, headers={'Content-Type': 'application/json', 'x-standly-signature': sig})",
    "    assert wr.status_code == 200 and wr.json()['result'] == 'processed', wr.text",
    "    rep = c.get('/api/reports/daily?date=2026-12-16').json()",
    "    circ = next(i for i in rep['insights'] if i['kind']=='circular_dependency')",
    "    print(json.dumps({'demo_call_id': call['call_id'], 'circular_id': circ['id'], 'circular_title': circ['title'], 'insight_count': len(rep['insights']), 'date': '2026-12-16'}))",
  ].join("\n");

  return new Promise((resolve, reject) => {
    const proc = spawn(PYTHON, ["-c", code], {
      cwd: REPO_ROOT,
      env: { ...process.env, STANDLY_DB_PATH: DEMO_DB, BOLNA_API_KEY: "", BOLNA_AGENT_ID: "", BOLNA_WEBHOOK_SECRET: WEBHOOK_SECRET },
    });
    let out = "";
    let err = "";
    proc.stdout.on("data", (d) => (out += d.toString()));
    proc.stderr.on("data", (d) => (err += d.toString()));
    proc.on("close", (rc) => {
      if (rc !== 0) {
        reject(new Error(`seed failed (${rc}): ${err}\n${out}`));
      } else {
        const line = out.trim().split("\n").pop();
        resolve(JSON.parse(line));
      }
    });
  });
}

class CDP {
  constructor(wsUrl) {
    this.ws = new WebSocket(wsUrl);
    this.id = 0;
    this.pending = new Map();
    this.ready = new Promise((res, rej) => {
      this.ws.addEventListener("open", res);
      this.ws.addEventListener("error", rej);
    });
    this.ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(ev.data.toString());
      if (msg.id && this.pending.has(msg.id)) {
        const { res, rej } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) rej(new Error(JSON.stringify(msg.error)));
        else res(msg.result);
      }
    });
  }
  send(method, params = {}) {
    const id = ++this.id;
    return new Promise((res, rej) => {
      this.pending.set(id, { res, rej });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  async eval(expression) {
    const r = await this.send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (r.exceptionDetails) {
      throw new Error(`eval error: ${JSON.stringify(r.exceptionDetails)}`);
    }
    return r.result?.value;
  }
  async goto(url, waitMs = 1200) {
    await this.send("Page.navigate", { url });
    await sleep(600);
    // Wait for Next.js dev compilation & full hydration
    const start = Date.now();
    while (Date.now() - start < 40000) {
      try {
        const ready = await this.eval(
          "document.readyState === 'complete' && document.body && document.body.innerText.trim().length > 0 && !document.title.includes('404') && !document.body.innerText.includes('Compiling')"
        );
        if (ready) break;
      } catch {
        // page navigating
      }
      await sleep(300);
    }
    await sleep(waitMs);
    await this.eval("document.fonts ? document.fonts.ready.then(() => true) : true");
    await sleep(250);
  }
  async shot(filename) {
    const { data } = await this.send("Page.captureScreenshot", { format: "png" });
    const full = path.join(SHOTS_DIR, filename);
    fs.writeFileSync(full, Buffer.from(data, "base64"));
    console.log(`captured ${filename}`);
  }
  close() {
    this.ws.close();
  }
}

async function loginViaApiInBrowser(cdp, email, passcode) {
  await cdp.eval(`
    fetch('/api/auth/login', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: ${JSON.stringify(email)}, passcode: ${JSON.stringify(passcode)} })
    }).then(r => { if (!r.ok) throw new Error('login failed ' + r.status); return r.json(); })
  `);
}

async function askVoiceInPage(cdp, question, screenshotPrefix) {
  await cdp.eval(`
    (() => {
      const inp = document.querySelector('input[type="text"], input[placeholder*="Ask"], input');
      if (!inp) return false;
      inp.focus();
      const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
      setter.call(inp, ${JSON.stringify(question)});
      inp.dispatchEvent(new Event('input', { bubbles: true }));
      return true;
    })()
  `);
  await sleep(300);
  if (screenshotPrefix) {
    await cdp.shot(`${screenshotPrefix}_typed.png`);
  }
  await cdp.eval(`
    (() => {
      const form = document.querySelector('form');
      if (form) { form.requestSubmit(); return true; }
      const btn = Array.from(document.querySelectorAll('button')).find(b => /ask|send/i.test(b.textContent || ''));
      if (btn) { btn.click(); return true; }
      return false;
    })()
  `);
  // Wait for FastAPI reply to render
  await sleep(1100);
  await cdp.eval("document.fonts ? document.fonts.ready.then(() => true) : true");
  await sleep(350);
  if (screenshotPrefix) {
    await cdp.shot(`${screenshotPrefix}_reply.png`);
  }
}

async function main() {
  console.log("Seeding isolated demo database...");
  const meta = await seedIsolatedDb();
  console.log("Seeded:", meta);

  const procs = [];
  const cleanup = () => {
    for (const p of procs) {
      try {
        p.kill("SIGTERM");
      } catch {
        // ignore
      }
    }
  };

  try {
    // 1. Start FastAPI
    const apiProc = spawn(
      PYTHON,
      ["-m", "uvicorn", "app.main:app", "--host", "127.0.0.1", "--port", String(API_PORT)],
      {
        cwd: BACKEND_DIR,
        env: {
          ...process.env,
          STANDLY_DB_PATH: DEMO_DB,
          BOLNA_API_KEY: "",
          BOLNA_AGENT_ID: "",
          BOLNA_FROM_NUMBER: "",
          BOLNA_WEBHOOK_SECRET: WEBHOOK_SECRET,
          CORS_ORIGINS: `http://localhost:${WEB_PORT},http://127.0.0.1:${WEB_PORT}`,
        },
        stdio: ["ignore", "pipe", "pipe"],
      }
    );
    apiProc.stderr.on("data", (d) => process.stderr.write("[api] " + d));
    apiProc.stdout.on("data", (d) => process.stdout.write("[api] " + d));
    procs.push(apiProc);
    await waitForUrl(`http://127.0.0.1:${API_PORT}/api/health`, 15000);
    console.log(`FastAPI ready on :${API_PORT}`);

    // 2. Start Next.js dev server on NEXT_PORT (avoids requiring next build)
    const webProc = spawn(
      process.execPath,
      [path.join(FRONTEND_DIR, "node_modules", "next", "dist", "bin", "next"), "dev", "-H", "127.0.0.1", "-p", String(NEXT_PORT)],
      {
        cwd: FRONTEND_DIR,
        env: { ...process.env, STANDLY_API_URL: `http://127.0.0.1:${API_PORT}` },
        stdio: ["ignore", "pipe", "pipe"],
      }
    );
    webProc.stderr.on("data", (d) => process.stderr.write("[web] " + d));
    webProc.stdout.on("data", (d) => process.stdout.write("[web] " + d));
    procs.push(webProc);
    await waitForUrl(`http://127.0.0.1:${NEXT_PORT}/login`, 90000);
    console.log(`Next.js ready on :${NEXT_PORT}`);

    // 2b. Tiny reverse proxy on WEB_PORT so browser /api/* always hits our isolated FastAPI API_PORT
    const proxy = http.createServer((req, res) => {
      const targetPort = (req.url || "").startsWith("/api/") ? API_PORT : NEXT_PORT;
      const proxyReq = http.request(
        {
          hostname: "127.0.0.1",
          port: targetPort,
          path: req.url,
          method: req.method,
          headers: { ...req.headers, host: `127.0.0.1:${targetPort}` },
        },
        (proxyRes) => {
          res.writeHead(proxyRes.statusCode || 502, proxyRes.headers);
          proxyRes.pipe(res, { end: true });
        }
      );
      proxyReq.on("error", (err) => {
        res.writeHead(502);
        res.end(String(err));
      });
      req.pipe(proxyReq, { end: true });
    });
    await new Promise((res) => proxy.listen(WEB_PORT, "127.0.0.1", res));
    procs.push({ kill: () => proxy.close() });
    console.log(`Isolated proxy ready on :${WEB_PORT} (/api/* -> :${API_PORT}, UI -> :${NEXT_PORT})`);

    // 3. Launch Chromium with CDP
    const userDataDir = path.join(__dirname, "chrome_profile");
    fs.mkdirSync(userDataDir, { recursive: true });
    const chromeProc = spawn(
      CHROME,
      [
        "--no-sandbox",
        "--disable-setuid-sandbox",
        `--remote-debugging-port=${CDP_PORT}`,
        `--user-data-dir=${userDataDir}`,
        "--disable-gpu",
        "--disable-dev-shm-usage",
        "--no-first-run",
        "--no-default-browser-check",
        "--window-size=1280,820",
        "about:blank",
      ],
      { stdio: ["ignore", "pipe", "pipe"] }
    );
    chromeProc.stderr.on("data", (d) => process.stderr.write("[chrome] " + d));
    chromeProc.stdout.on("data", (d) => process.stdout.write("[chrome] " + d));
    procs.push(chromeProc);
    const listRes = await waitForUrl(`http://127.0.0.1:${CDP_PORT}/json/list`);
    const targets = await listRes.json();
    const pageTarget = targets.find((t) => t.type === "page") || targets[0];
    const cdp = new CDP(pageTarget.webSocketDebuggerUrl);
    await cdp.ready;

    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 1280,
      height: 820,
      deviceScaleFactor: 2,
      mobile: false,
    });

    const base = `http://127.0.0.1:${WEB_PORT}`;

    // Scene 2: Login page
    await cdp.goto(`${base}/login`, 1000);
    await cdp.shot("01_login.png");

    // Highlight Engineering Manager button/card visually before signing in
    await cdp.eval(`
      (() => {
        const cards = Array.from(document.querySelectorAll('button, [role="button"], li, div'));
        const mgr = cards.find(el => el.textContent && el.textContent.includes('Vikramaditya Bose') && el.getBoundingClientRect().height < 140 && el.getBoundingClientRect().height > 30);
        if (mgr) {
          mgr.style.outline = '4px solid #2b2eff';
          mgr.style.outlineOffset = '2px';
          mgr.style.background = '#c8ff3e';
        }
      })()
    `);
    await sleep(250);
    await cdp.shot("01b_login_mgr.png");

    // Sign in as Manager (full team + calls + verify permissions)
    await loginViaApiInBrowser(cdp, "em.platform@technova.example", "mgr-eng");

    // Scene 3: Multi-day progression
    await cdp.goto(`${base}/?date=2026-12-14`, 1000);
    await cdp.shot("02_brief_dec14.png");
    await cdp.goto(`${base}/?date=2026-12-15`, 900);
    await cdp.shot("02_brief_dec15.png");
    await cdp.goto(`${base}/?date=2026-12-16`, 1000);
    await cdp.shot("02_brief_dec16.png");

    // Scene 4: REALTIME CONVERSATION SEQUENCE
    await cdp.goto(`${base}/?date=2026-12-16&previewState=listening`, 900);
    await cdp.shot("03_conv_listening.png");

    await cdp.goto(`${base}/?date=2026-12-16&previewState=thinking`, 900);
    await cdp.shot("03_conv_thinking.png");

    await cdp.goto(`${base}/?date=2026-12-16`, 900);
    await askVoiceInPage(cdp, "What is blocking Rahul and Priya?", "03_conv_q1");
    await sleep(400);
    await askVoiceInPage(cdp, "What about Arjun?", "04_conv_q2");

    // Capture full brief insights grid scrolled slightly on Dec 16
    await cdp.goto(`${base}/?date=2026-12-16`, 900);
    await cdp.eval("window.scrollTo(0, 520)");
    await sleep(300);
    await cdp.shot("02b_brief_cards.png");

    // Scene 1 & 5: Circular dependency conflict & verification
    await cdp.goto(`${base}/items/${meta.circular_id}?date=2026-12-16`, 1000);
    await cdp.shot("05_item_conflict.png");

    // Scroll to related commitments before verifying
    await cdp.eval("window.scrollTo(0, 900)");
    await sleep(350);
    await cdp.shot("05_item_verify_before.png");

    // Click real Verify button!
    const clickedVerify = await cdp.eval(`
      (() => {
        const btn = Array.from(document.querySelectorAll('button')).find(b => /verify/i.test(b.textContent || ''));
        if (btn) { btn.click(); return true; }
        return false;
      })()
    `);
    console.log("Clicked Verify button:", clickedVerify);
    await sleep(1000);
    await cdp.shot("05_item_verify_after.png");

    // Scene 6: Directory & Call Transcript + Extracted Update
    await cdp.goto(`${base}/team`, 900);
    await cdp.shot("06_team_dir.png");

    await cdp.goto(`${base}/calls/${meta.demo_call_id}`, 900);
    await cdp.shot("06_call_transcript.png");

    // Scene 7: C-Level Executive & Access + Team self-scope
    await cdp.eval("fetch('/api/auth/logout', { method: 'POST' })");
    await loginViaApiInBrowser(cdp, "cto@technova.example", "exec-cto");
    await cdp.goto(`${base}/executive`, 1000);
    await cdp.shot("07_exec_overview.png");
    await cdp.goto(`${base}/access`, 900);
    await cdp.shot("07_access_roles.png");

    await cdp.eval("fetch('/api/auth/logout', { method: 'POST' })");
    await loginViaApiInBrowser(cdp, "divya.rao@technova.example", "team-fe");
    await cdp.goto(`${base}/?date=2026-12-16`, 900);
    await cdp.shot("07_team_scoped.png");

    fs.writeFileSync(path.join(__dirname, "meta.json"), JSON.stringify(meta, null, 2));
    cdp.close();
    console.log("All screenshots captured successfully.");
  } finally {
    cleanup();
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
