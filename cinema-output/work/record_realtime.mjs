// TRUE CONTINUOUS REAL-TIME SCREEN RECORDING via Chromium CDP Page.startScreencast.
// Zero static slides! Captures actual live cursor glides, click ripples, character-by-character
// typing, real FastAPI /api/voice/query replies, live CSS animations, smooth scrolling,
// real Verify button click, and real Next.js navigation — piped straight to ffmpeg MP4s.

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
const CLIPS_DIR = path.join(__dirname, "raw_clips");
fs.mkdirSync(CLIPS_DIR, { recursive: true });

const PYTHON = path.join(BACKEND_DIR, ".venv", "Scripts", "python.exe");
const CHROME = path.join(
  process.env.LOCALAPPDATA || "",
  "ms-playwright",
  "chromium_headless_shell-1255",
  "chrome-headless-shell-win64",
  "chrome-headless-shell.exe"
);

const API_PORT = 8021;
const NEXT_PORT = 3022;
const WEB_PORT = 3021;
const CDP_PORT = 9241;
const DEMO_DB = path.join(__dirname, "cinema_demo.db");
const WEBHOOK_SECRET = crypto.randomBytes(16).toString("hex");
const SEED_FILE = path.join(REPO_ROOT, "seeds", "seed.original.json");

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitForUrl(url, ms = 60000) {
  const start = Date.now();
  while (Date.now() - start < ms) {
    try {
      const r = await fetch(url);
      if (r.ok || r.status === 307 || r.status === 302 || r.status === 401) return r;
    } catch {
      // retry
    }
    await sleep(250);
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
    "    payload = {'event_id': 'cinema-evt-001', 'execution_id': call['execution_id'], 'status': 'completed', 'transcript': transcript}",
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

// Injected visual cursor + click ripple so every real hover & click reads like Screen Studio.
const CURSOR_SCRIPT = `
(() => {
  if (window.__standlyCursorReady) return;
  window.__standlyCursorReady = true;
  function ensure() {
    if (!document.body) return null;
    let c = document.getElementById('__sc_cursor');
    if (!c) {
      const style = document.createElement('style');
      style.textContent = \`
        #__sc_cursor {
          position: fixed; top: 0; left: 0; width: 26px; height: 26px;
          pointer-events: none; z-index: 2147483647;
          transform: translate(640px, 400px);
          transition: transform 0.55s cubic-bezier(0.22, 1, 0.36, 1);
          filter: drop-shadow(0 4px 8px rgba(0,0,0,0.35));
        }
        .__sc_ripple {
          position: fixed; width: 18px; height: 18px; border-radius: 999px;
          border: 3px solid #2b2eff; background: rgba(200,255,62,0.5);
          pointer-events: none; z-index: 2147483646;
          transform: translate(-50%, -50%) scale(0.4); opacity: 1;
          animation: __sc_pop 0.55s cubic-bezier(0.22, 1, 0.36, 1) forwards;
        }
        @keyframes __sc_pop {
          to { transform: translate(-50%, -50%) scale(3.8); opacity: 0; }
        }
        /* Keep equalizer lively in screencast recordings */
        .eq-bar {
          transition: height 0.14s ease-out !important;
        }
      \`;
      document.head.appendChild(style);
      c = document.createElement('div');
      c.id = '__sc_cursor';
      c.innerHTML = '<svg width="26" height="26" viewBox="0 0 24 24" fill="none"><path d="M4 2L20 11.2L12.6 13.1L9.6 20.5L4 2Z" fill="#0e0f12" stroke="#c8ff3e" stroke-width="2" stroke-linejoin="round"/></svg>';
      document.body.appendChild(c);
    }
    return c;
  }
  window.__moveCursor = (x, y, ms = 550) => {
    const c = ensure();
    if (!c) return;
    c.style.transition = 'transform ' + ms + 'ms cubic-bezier(0.22, 1, 0.36, 1)';
    c.style.transform = 'translate(' + x + 'px, ' + y + 'px)';
  };
  window.__clickRipple = (x, y) => {
    if (!document.body) return;
    const r = document.createElement('div');
    r.className = '__sc_ripple';
    r.style.left = x + 'px';
    r.style.top = y + 'px';
    document.body.appendChild(r);
    setTimeout(() => r.remove(), 620);
  };
  document.addEventListener('DOMContentLoaded', ensure);
  ensure();
})();
`;

class CDP {
  constructor(wsUrl) {
    this.ws = new WebSocket(wsUrl);
    this.id = 0;
    this.pending = new Map();
    this.handlers = new Map();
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
      } else if (msg.method && this.handlers.has(msg.method)) {
        for (const fn of this.handlers.get(msg.method)) fn(msg.params);
      }
    });
  }
  on(method, fn) {
    if (!this.handlers.has(method)) this.handlers.set(method, []);
    this.handlers.get(method).push(fn);
  }
  off(method, fn) {
    const arr = this.handlers.get(method) || [];
    this.handlers.set(method, arr.filter((x) => x !== fn));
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
    if (r.exceptionDetails) throw new Error(`eval err: ${JSON.stringify(r.exceptionDetails)}`);
    return r.result?.value;
  }
  async waitReady(ms = 30000) {
    const start = Date.now();
    while (Date.now() - start < ms) {
      try {
        const ok = await this.eval("document.readyState === 'complete' && document.body && document.body.innerText.trim().length > 0");
        if (ok) break;
      } catch {
        // retry
      }
      await sleep(200);
    }
    await this.eval("document.fonts ? document.fonts.ready.then(() => true) : true");
  }
  async goto(url, waitMs = 450) {
    await this.send("Page.navigate", { url });
    await sleep(300);
    await this.waitReady();
    await sleep(waitMs);
    await this.eval(CURSOR_SCRIPT);
  }
  async moveToSelector(selector, textMatch = null, ms = 600) {
    const pt = await this.eval(`
      (() => {
        const els = Array.from(document.querySelectorAll(${JSON.stringify(selector)}));
        const el = ${textMatch ? `els.find(e => (e.textContent || '').toLowerCase().includes(${JSON.stringify(textMatch.toLowerCase())}))` : "els[0]"};
        if (!el) return null;
        el.scrollIntoView({ behavior: 'smooth', block: 'center' });
        const r = el.getBoundingClientRect();
        return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) };
      })()
    `);
    if (!pt) return null;
    await sleep(350);
    // Re-read after scroll
    const pt2 = await this.eval(`
      (() => {
        const els = Array.from(document.querySelectorAll(${JSON.stringify(selector)}));
        const el = ${textMatch ? `els.find(e => (e.textContent || '').toLowerCase().includes(${JSON.stringify(textMatch.toLowerCase())}))` : "els[0]"};
        if (!el) return null;
        const r = el.getBoundingClientRect();
        return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) };
      })()
    `);
    const target = pt2 || pt;
    await this.eval(`window.__moveCursor(${target.x}, ${target.y}, ${ms})`);
    await sleep(ms + 80);
    return target;
  }
  async clickSelector(selector, textMatch = null) {
    const pt = await this.moveToSelector(selector, textMatch, 520);
    if (!pt) return false;
    await this.eval(`window.__clickRipple(${pt.x}, ${pt.y})`);
    await sleep(160);
    await this.send("Input.dispatchMouseEvent", { type: "mousePressed", x: pt.x, y: pt.y, button: "left", clickCount: 1 });
    await sleep(60);
    await this.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: pt.x, y: pt.y, button: "left", clickCount: 1 });
    return true;
  }
  async typeSlowly(selector, text, charMs = 58) {
    await this.clickSelector(selector);
    await sleep(180);
    // Clear existing
    await this.eval(`
      (() => {
        const inp = document.querySelector(${JSON.stringify(selector)});
        if (!inp) return;
        const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
        setter.call(inp, '');
        inp.dispatchEvent(new Event('input', { bubbles: true }));
        inp.focus();
      })()
    `);
    for (const ch of text) {
      await this.send("Input.dispatchKeyEvent", { type: "char", text: ch });
      await sleep(charMs + Math.floor(Math.random() * 24));
    }
  }
  async smoothScroll(targetY, durationMs = 1100) {
    await this.eval(`
      new Promise(res => {
        const startY = window.scrollY;
        const delta = ${targetY} - startY;
        const t0 = performance.now();
        function step(t) {
          const p = Math.min(1, (t - t0) / ${durationMs});
          const ease = p < 0.5 ? 2*p*p : 1 - Math.pow(-2*p+2, 2)/2;
          window.scrollTo(0, startY + delta * ease);
          if (p < 1) requestAnimationFrame(step);
          else res(true);
        }
        requestAnimationFrame(step);
      })
    `);
  }
  close() {
    this.ws.close();
  }
}

// Continuous screencast recorder: captures every real compositor frame into JPEG sequence
// with exact timestamps, then converts to smooth CFR 30fps MP4 via ffmpeg concat demuxer.
async function recordScene(cdp, name, width, height, bodyFn) {
  const dir = path.join(CLIPS_DIR, name);
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });

  const frames = [];
  const startWall = Date.now();
  let stopped = false;

  const handler = async (params) => {
    if (stopped) return;
    const t = Date.now() - startWall;
    const idx = frames.length;
    const file = path.join(dir, `f_${String(idx).padStart(5, "0")}.jpg`);
    frames.push({ file, t });
    fs.writeFileSync(file, Buffer.from(params.data, "base64"));
    cdp.send("Page.screencastFrameAck", { sessionId: params.sessionId }).catch(() => {});
  };

  cdp.on("Page.screencastFrame", handler);
  await cdp.send("Page.startScreencast", {
    format: "jpeg",
    quality: 92,
    maxWidth: width,
    maxHeight: height,
    everyNthFrame: 1,
  });

  // Drive a tiny rAF pulse inside the page so even idle pauses produce steady frames.
  await cdp.eval(`
    window.__scPulse = true;
    (() => {
      let tick = 0;
      function p() {
        if (!window.__scPulse) return;
        tick++;
        const el = document.documentElement;
        if (el) el.dataset.scTick = String(tick % 2);
        requestAnimationFrame(p);
      }
      requestAnimationFrame(p);
    })();
  `);

  try {
    await bodyFn();
  } finally {
    stopped = true;
    await cdp.eval("window.__scPulse = false").catch(() => {});
    await cdp.send("Page.stopScreencast").catch(() => {});
    cdp.off("Page.screencastFrame", handler);
  }

  const endWall = Date.now() - startWall;
  if (frames.length < 2) throw new Error(`Scene ${name} captured too few frames (${frames.length})`);

  // Write exact-duration concat file so playback matches real wall-clock speed smoothly!
  const concatLines = [];
  for (let i = 0; i < frames.length; i++) {
    const durMs = i < frames.length - 1 ? Math.max(16, frames[i + 1].t - frames[i].t) : Math.max(33, endWall - frames[i].t);
    concatLines.push(`file '${frames[i].file.replace(/\\/g, "/")}'`);
    concatLines.push(`duration ${(durMs / 1000).toFixed(4)}`);
  }
  concatLines.push(`file '${frames[frames.length - 1].file.replace(/\\/g, "/")}'`);
  const listPath = path.join(dir, "frames.txt");
  fs.writeFileSync(listPath, concatLines.join("\n"), "utf-8");

  const outMp4 = path.join(CLIPS_DIR, `${name}.mp4`);
  await new Promise((res, rej) => {
    const p = spawn("ffmpeg", [
      "-y", "-hide_banner", "-loglevel", "error",
      "-f", "concat", "-safe", "0", "-i", listPath,
      "-vf", `scale=${width}:${height}:force_original_aspect_ratio=decrease,pad=${width}:${height}:(ow-iw)/2:(oh-ih)/2:color=#fbfbf8,fps=30,format=yuv420p`,
      "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-r", "30",
      outMp4,
    ], { stdio: ["ignore", "pipe", "pipe"] });
    let err = "";
    p.stderr.on("data", (d) => (err += d.toString()));
    p.on("close", (rc) => (rc === 0 ? res() : rej(new Error(`ffmpeg ${name} (${rc}): ${err}`))));
  });

  console.log(`Recorded ${name}.mp4 — ${frames.length} live frames, ${(endWall / 1000).toFixed(2)}s real time`);
  return { name, mp4: outMp4, frames: frames.length, duration: +(endWall / 1000).toFixed(2) };
}

async function main() {
  console.log("Seeding isolated DB for real-time cinema capture...");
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
    const api = spawn(PYTHON, ["-m", "uvicorn", "app.main:app", "--host", "127.0.0.1", "--port", String(API_PORT)], {
      cwd: BACKEND_DIR,
      env: { ...process.env, STANDLY_DB_PATH: DEMO_DB, BOLNA_API_KEY: "", BOLNA_AGENT_ID: "", BOLNA_WEBHOOK_SECRET: WEBHOOK_SECRET, CORS_ORIGINS: `http://127.0.0.1:${WEB_PORT}` },
      stdio: "ignore",
    });
    procs.push(api);
    await waitForUrl(`http://127.0.0.1:${API_PORT}/api/health`);

    const web = spawn(process.execPath, [path.join(FRONTEND_DIR, "node_modules", "next", "dist", "bin", "next"), "dev", "-H", "127.0.0.1", "-p", String(NEXT_PORT)], {
      cwd: FRONTEND_DIR,
      env: { ...process.env, STANDLY_API_URL: `http://127.0.0.1:${API_PORT}` },
      stdio: "ignore",
    });
    procs.push(web);
    await waitForUrl(`http://127.0.0.1:${NEXT_PORT}/login`, 90000);

    const proxy = http.createServer((req, res) => {
      const tp = (req.url || "").startsWith("/api/") ? API_PORT : NEXT_PORT;
      const pr = http.request({ hostname: "127.0.0.1", port: tp, path: req.url, method: req.method, headers: { ...req.headers, host: `127.0.0.1:${tp}` } }, (pres) => {
        res.writeHead(pres.statusCode || 502, pres.headers);
        pres.pipe(res, { end: true });
      });
      pr.on("error", (e) => {
        res.writeHead(502);
        res.end(String(e));
      });
      req.pipe(pr, { end: true });
    });
    await new Promise((r) => proxy.listen(WEB_PORT, "127.0.0.1", r));
    procs.push({ kill: () => proxy.close() });

    // Pre-warm key routes so recordings have zero Next.js dev compile stalls!
    const base = `http://127.0.0.1:${WEB_PORT}`;
    const prof = path.join(__dirname, "chrome_cinema_prof");
    fs.mkdirSync(prof, { recursive: true });
    const chrome = spawn(CHROME, ["--no-sandbox", "--disable-setuid-sandbox", `--remote-debugging-port=${CDP_PORT}`, `--user-data-dir=${prof}`, "--disable-gpu", "--disable-dev-shm-usage", "--no-first-run", "about:blank"], { stdio: "ignore" });
    procs.push(chrome);

    const targets = await (await waitForUrl(`http://127.0.0.1:${CDP_PORT}/json/list`)).json();
    const pt = targets.find((t) => t.type === "page") || targets[0];
    const cdp = new CDP(pt.webSocketDebuggerUrl);
    await cdp.ready;
    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");
    await cdp.send("Page.addScriptToEvaluateOnNewDocument", { source: CURSOR_SCRIPT });

    // Desktop 1280x720 (clean 16:9 native aspect ratio!)
    await cdp.send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 720, deviceScaleFactor: 1.5, mobile: false });

    // Warm routes & sign in as Manager
    await cdp.goto(`${base}/login`, 300);
    await cdp.eval(`fetch('/api/auth/login',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({email:'em.platform@technova.example',passcode:'mgr-eng'})})`);
    for (const route of [`/?date=2026-12-16`, `/items/${meta.circular_id}?date=2026-12-16`, `/calls/${meta.demo_call_id}`, `/team`]) {
      await cdp.goto(`${base}${route}`, 200);
    }
    await cdp.eval(`fetch('/api/auth/logout',{method:'POST'})`);

    const manifest = [];

    // ── SCENE 1: REAL-TIME HOOK — Rahul ↔ Priya conflict card + live scroll (5s)
    await cdp.eval(`fetch('/api/auth/login',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({email:'em.platform@technova.example',passcode:'mgr-eng'})})`);
    await cdp.goto(`${base}/items/${meta.circular_id}?date=2026-12-16`, 500);
    manifest.push(await recordScene(cdp, "01_hook", 1280, 720, async () => {
      await sleep(700);
      await cdp.moveToSelector("blockquote", "Waiting for the frontend", 750);
      await sleep(600);
      await cdp.moveToSelector("blockquote", "Waiting for the backend", 650);
      await sleep(800);
      await cdp.smoothScroll(280, 800);
      await sleep(900);
    }));

    // ── SCENE 2: REAL-TIME LIVE CONVERSATION — typing, submit, live FastAPI reply, follow-up! (14s)
    await cdp.goto(`${base}/?date=2026-12-16`, 600);
    manifest.push(await recordScene(cdp, "02_live_chat", 1280, 720, async () => {
      await sleep(500);
      await cdp.moveToSelector(".date-tab", "15 Dec", 520);
      await sleep(250);
      await cdp.clickSelector(".date-tab", "16 Dec");
      await sleep(450);
      // Real character-by-character typing into the live Ask box!
      await cdp.typeSlowly('input[placeholder*="Ask"], input[type="text"]', "What is blocking Rahul and Priya?", 52);
      await sleep(300);
      await cdp.clickSelector("button", "Ask");
      await sleep(1600);
      await cdp.smoothScroll(410, 900);
      await sleep(1500);
      // Scroll back and ask a LIVE follow-up!
      await cdp.smoothScroll(0, 700);
      await sleep(300);
      await cdp.typeSlowly('input[placeholder*="Ask"], input[type="text"]', "What about Arjun?", 62);
      await sleep(250);
      await cdp.clickSelector("button", "Ask");
      await sleep(1500);
      await cdp.smoothScroll(410, 800);
      await sleep(1600);
    }));

    // ── SCENE 3: REAL VERIFY CLICK — live state flip on commitments! (7s)
    await cdp.goto(`${base}/items/${meta.circular_id}?date=2026-12-16`, 500);
    manifest.push(await recordScene(cdp, "03_verify_click", 1280, 720, async () => {
      await sleep(400);
      await cdp.smoothScroll(760, 1000);
      await sleep(800);
      await cdp.clickSelector("button", "Verify");
      await sleep(2000);
      await cdp.moveToSelector(".sticker.mint", "verified", 500);
      await sleep(1200);
    }));

    // ── SCENE 4: REAL CALL TRANSCRIPT + EXTRACTED UPDATE (8s)
    await cdp.goto(`${base}/team`, 500);
    manifest.push(await recordScene(cdp, "04_call_flow", 1280, 720, async () => {
      await sleep(600);
      await cdp.moveToSelector("button", "Call", 700);
      await sleep(600);
      await cdp.clickSelector("a", "Calls");
      await sleep(1100);
      await cdp.waitReady();
      await cdp.eval(CURSOR_SCRIPT);
      await sleep(600);
      await cdp.clickSelector("a", "Karan Joshi");
      await sleep(900);
      await cdp.waitReady();
      await cdp.eval(CURSOR_SCRIPT);
      await sleep(900);
      await cdp.smoothScroll(160, 800);
      await sleep(1800);
    }));

    // ── SCENE 5: LIVE RBAC SWITCH (C-Level 15/15 -> Team 1/15) (8s)
    await cdp.eval(`fetch('/api/auth/logout',{method:'POST'})`);
    await cdp.eval(`fetch('/api/auth/login',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({email:'cto@technova.example',passcode:'exec-cto'})})`);
    await cdp.goto(`${base}/executive`, 500);
    manifest.push(await recordScene(cdp, "05_rbac_live", 1280, 720, async () => {
      await sleep(900);
      await cdp.smoothScroll(260, 900);
      await sleep(900);
      await cdp.clickSelector("a", "Roles");
      await sleep(1000);
      await cdp.waitReady();
      await cdp.eval(CURSOR_SCRIPT);
      await sleep(1100);
      // Real sign-out + switch to Team contributor live!
      await cdp.eval(`fetch('/api/auth/logout',{method:'POST'}).then(()=>fetch('/api/auth/login',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({email:'divya.rao@technova.example',passcode:'team-fe'})})).then(()=>{location.href='/?date=2026-12-16'})`);
      await sleep(1300);
      await cdp.waitReady();
      await cdp.eval(CURSOR_SCRIPT);
      await sleep(1500);
    }));

    // ── SCENE 6: TRUE MOBILE WEB (390x844) REAL-TIME TYPING & REPLY! (9s)
    await cdp.send("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    await cdp.eval(`fetch('/api/auth/logout',{method:'POST'}).then(()=>fetch('/api/auth/login',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({email:'em.platform@technova.example',passcode:'mgr-eng'})}))`);
    await cdp.goto(`${base}/?date=2026-12-16`, 600);
    manifest.push(await recordScene(cdp, "06_mobile_live", 390, 844, async () => {
      await sleep(500);
      await cdp.smoothScroll(340, 850);
      await sleep(400);
      await cdp.typeSlowly('input[placeholder*="Ask"], input[type="text"]', "What about Arjun?", 68);
      await sleep(300);
      await cdp.clickSelector("button", "Ask");
      await sleep(1700);
      await cdp.smoothScroll(680, 900);
      await sleep(1800);
    }));

    fs.writeFileSync(path.join(CLIPS_DIR, "manifest.json"), JSON.stringify({ meta, manifest }, null, 2));
    cdp.close();
    console.log("\nAll real-time continuous clips recorded!");
  } finally {
    cleanup();
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
