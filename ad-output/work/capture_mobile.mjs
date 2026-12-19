// Captures real responsive mobile web UI (390x844 @2x retina = 780x1688)
// from an isolated FastAPI + Next.js instance seeded from seeds/seed.original.json.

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
const SHOTS_DIR = path.join(__dirname, "mobile_shots");
fs.mkdirSync(SHOTS_DIR, { recursive: true });

const PYTHON = path.join(BACKEND_DIR, ".venv", "Scripts", "python.exe");
const CHROME = path.join(
  process.env.LOCALAPPDATA || "",
  "ms-playwright",
  "chromium_headless_shell-1255",
  "chrome-headless-shell-win64",
  "chrome-headless-shell.exe"
);

const API_PORT = 8019;
const NEXT_PORT = 3020;
const WEB_PORT = 3019;
const CDP_PORT = 9235;
const DEMO_DB = path.join(__dirname, "ad_demo.db");
const WEBHOOK_SECRET = crypto.randomBytes(16).toString("hex");
const SEED_FILE = path.join(REPO_ROOT, "seeds", "seed.original.json");

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitForUrl(url, timeoutMs = 60000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const r = await fetch(url);
      if (r.ok || r.status === 307 || r.status === 302 || r.status === 401) return r;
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
    "    payload = {'event_id': 'ad-evt-001', 'execution_id': call['execution_id'], 'status': 'completed', 'transcript': transcript}",
    "    raw = json.dumps(payload).encode('utf-8')",
    "    sig = 'sha256=' + hmac.new(secret.encode(), raw, hashlib.sha256).hexdigest()",
    "    wr = c.post('/api/webhooks/bolna', content=raw, headers={'Content-Type': 'application/json', 'x-standly-signature': sig})",
    "    assert wr.status_code == 200 and wr.json()['result'] == 'processed', wr.text",
    "    rep = c.get('/api/reports/daily?date=2026-12-16').json()",
    "    circ = next(i for i in rep['insights'] if i['kind']=='circular_dependency')",
    "    print(json.dumps({'demo_call_id': call['call_id'], 'circular_id': circ['id']}))",
  ].join("\n");

  return new Promise((resolve, reject) => {
    const p = spawn(PYTHON, ["-c", code], {
      cwd: REPO_ROOT,
      env: { ...process.env, STANDLY_DB_PATH: DEMO_DB, BOLNA_API_KEY: "", BOLNA_AGENT_ID: "", BOLNA_WEBHOOK_SECRET: WEBHOOK_SECRET },
    });
    let out = "";
    let err = "";
    p.stdout.on("data", (d) => (out += d.toString()));
    p.stderr.on("data", (d) => (err += d.toString()));
    p.on("close", (rc) => {
      if (rc !== 0) reject(new Error(`seed failed (${rc}): ${err}\n${out}`));
      else resolve(JSON.parse(out.trim().split("\n").pop()));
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
    const r = await this.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails));
    return r.result?.value;
  }
  async goto(url, waitMs = 1000) {
    await this.send("Page.navigate", { url });
    await sleep(500);
    const start = Date.now();
    while (Date.now() - start < 40000) {
      try {
        const ok = await this.eval(
          "document.readyState === 'complete' && document.body && document.body.innerText.trim().length > 0 && !document.title.includes('404')"
        );
        if (ok) break;
      } catch {
        // retry
      }
      await sleep(300);
    }
    await sleep(waitMs);
    await this.eval("document.fonts ? document.fonts.ready.then(() => true) : true");
    await sleep(250);
  }
  async shot(filename) {
    const { data } = await this.send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(path.join(SHOTS_DIR, filename), Buffer.from(data, "base64"));
    console.log(`captured ${filename}`);
  }
  close() {
    this.ws.close();
  }
}

async function askVoice(cdp, q, prefix) {
  await cdp.eval(`
    (() => {
      const inp = document.querySelector('input[type="text"], input[placeholder*="Ask"], input');
      if (!inp) return false;
      inp.focus();
      const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
      setter.call(inp, ${JSON.stringify(q)});
      inp.dispatchEvent(new Event('input', { bubbles: true }));
      return true;
    })()
  `);
  await sleep(300);
  await cdp.shot(`${prefix}_typed.png`);
  await cdp.eval(`
    (() => {
      const form = document.querySelector('form');
      if (form) { form.requestSubmit(); return true; }
      return false;
    })()
  `);
  await sleep(1100);
  await cdp.eval("window.scrollTo({ top: 380, behavior: 'instant' })");
  await sleep(250);
  await cdp.shot(`${prefix}_reply.png`);
}

async function main() {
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
    const api = spawn(
      PYTHON,
      ["-m", "uvicorn", "app.main:app", "--host", "127.0.0.1", "--port", String(API_PORT)],
      {
        cwd: BACKEND_DIR,
        env: { ...process.env, STANDLY_DB_PATH: DEMO_DB, BOLNA_API_KEY: "", BOLNA_AGENT_ID: "", BOLNA_WEBHOOK_SECRET: WEBHOOK_SECRET, CORS_ORIGINS: `http://127.0.0.1:${WEB_PORT}` },
        stdio: "ignore",
      }
    );
    procs.push(api);
    await waitForUrl(`http://127.0.0.1:${API_PORT}/api/health`);

    const web = spawn(
      process.execPath,
      [path.join(FRONTEND_DIR, "node_modules", "next", "dist", "bin", "next"), "dev", "-H", "127.0.0.1", "-p", String(NEXT_PORT)],
      {
        cwd: FRONTEND_DIR,
        env: { ...process.env, STANDLY_API_URL: `http://127.0.0.1:${API_PORT}` },
        stdio: "ignore",
      }
    );
    procs.push(web);
    await waitForUrl(`http://127.0.0.1:${NEXT_PORT}/login`, 90000);

    const proxy = http.createServer((req, res) => {
      const targetPort = (req.url || "").startsWith("/api/") ? API_PORT : NEXT_PORT;
      const pr = http.request(
        { hostname: "127.0.0.1", port: targetPort, path: req.url, method: req.method, headers: { ...req.headers, host: `127.0.0.1:${targetPort}` } },
        (pres) => {
          res.writeHead(pres.statusCode || 502, pres.headers);
          pres.pipe(res, { end: true });
        }
      );
      pr.on("error", (e) => {
        res.writeHead(502);
        res.end(String(e));
      });
      req.pipe(pr, { end: true });
    });
    await new Promise((r) => proxy.listen(WEB_PORT, "127.0.0.1", r));
    procs.push({ kill: () => proxy.close() });

    const userDataDir = path.join(__dirname, "chrome_mob_profile");
    fs.mkdirSync(userDataDir, { recursive: true });
    const chrome = spawn(
      CHROME,
      ["--no-sandbox", "--disable-setuid-sandbox", `--remote-debugging-port=${CDP_PORT}`, `--user-data-dir=${userDataDir}`, "--disable-gpu", "--disable-dev-shm-usage", "--no-first-run", "about:blank"],
      { stdio: "ignore" }
    );
    procs.push(chrome);

    const targets = await (await waitForUrl(`http://127.0.0.1:${CDP_PORT}/json/list`)).json();
    const pageTarget = targets.find((t) => t.type === "page") || targets[0];
    const cdp = new CDP(pageTarget.webSocketDebuggerUrl);
    await cdp.ready;
    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");
    // True mobile viewport (iPhone 13/14 class: 390x844 @2x retina)
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 390,
      height: 844,
      deviceScaleFactor: 2,
      mobile: true,
    });

    const base = `http://127.0.0.1:${WEB_PORT}`;
    await cdp.goto(`${base}/login`, 900);
    await cdp.eval(`
      fetch('/api/auth/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ email: 'em.platform@technova.example', passcode: 'mgr-eng' })
      }).then(r => r.json())
    `);

    await cdp.goto(`${base}/?date=2026-12-16`, 900);
    await cdp.shot("mob_brief.png");

    await cdp.goto(`${base}/?date=2026-12-16&previewState=listening`, 800);
    await cdp.eval("window.scrollTo({ top: 320, behavior: 'instant' })");
    await sleep(250);
    await cdp.shot("mob_listen.png");

    await cdp.goto(`${base}/?date=2026-12-16&previewState=thinking`, 800);
    await cdp.eval("window.scrollTo({ top: 320, behavior: 'instant' })");
    await sleep(250);
    await cdp.shot("mob_thinking.png");

    await cdp.goto(`${base}/?date=2026-12-16`, 800);
    await askVoice(cdp, "What is blocking Rahul and Priya?", "mob_q1");

    await cdp.goto(`${base}/?date=2026-12-16`, 800);
    await askVoice(cdp, "What about Arjun?", "mob_q2");

    await cdp.goto(`${base}/items/${meta.circular_id}?date=2026-12-16`, 900);
    await cdp.shot("mob_item.png");

    await cdp.goto(`${base}/calls/${meta.demo_call_id}`, 900);
    await cdp.shot("mob_call.png");
    await cdp.eval("window.scrollTo({ top: 460, behavior: 'instant' })");
    await sleep(250);
    await cdp.shot("mob_call_extracted.png");

    await cdp.goto(`${base}/team`, 800);
    await cdp.shot("mob_team.png");

    cdp.close();
    console.log("Mobile screenshots complete.");
  } finally {
    cleanup();
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
