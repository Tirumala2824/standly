// Renders the 64.0s high-energy Gen Z Standly marketing ad (NOT a slideshow!):
// alternating color worlds, sleek iPhone bezel for real 390x844 mobile web shots,
// animated agent-call dialogue bubbles, SIMULATED CALL / SAMPLE DATA honesty badges,
// smooth 30fps zoompan motion, and ad_soundtrack.wav (120 BPM).
//
// Exports both:
//   ad-output/standly-ad-vertical-1080x1920.mp4
//   ad-output/standly-ad-landscape-1920x1080.mp4

import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const OUT_DIR = path.resolve(__dirname, "..");
const REPO_ROOT = path.resolve(OUT_DIR, "..");
const DESK_DIR = path.join(REPO_ROOT, "video-output", "work", "shots");
const MOB_DIR = path.join(__dirname, "mobile_shots");
const AUDIO = path.join(__dirname, "ad_soundtrack.wav");

const CHROME = path.join(
  process.env.LOCALAPPDATA || "",
  "ms-playwright",
  "chromium_headless_shell-1255",
  "chrome-headless-shell-win64",
  "chrome-headless-shell.exe"
);

const FPS = 30;
const TOTAL = 64.0;
const CDP_PORT = 9237;

// 64.0s exact timeline matching ad_soundtrack.wav (120 BPM).
// theme: "dark" | "lime" | "cobalt" | "light" | "coral"
const CLIPS = [
  // ── SCENE 1: HOOK (0 -> 4s) ────────────────────────────────────────────────
  {
    id: "h1_stop", dur: 2.0, kind: "desktop", shot: path.join(DESK_DIR, "05_item_conflict.png"),
    theme: "dark", badge: "HOOK · 0:00", h1: "STOP DOING", h2: "10AM STANDUPS.",
    h2bg: "#ff5545", cap: "Two devs waited on each other for 2 days.",
    z0: 1.0, z1: 1.12, fx: 0.5, fy: 0.42,
  },
  {
    id: "h2_caught", dur: 2.0, kind: "desktop", shot: path.join(DESK_DIR, "05_item_conflict.png"),
    theme: "lime", badge: "RECEIPTS", h1: "STANDLY", h2: "CAUGHT IT.",
    h2bg: "#0e0f12", cap: "Zero meetings. Both exact quotes cited automatically.",
    z0: 1.04, z1: 1.14, fx: 0.45, fy: 0.54,
  },

  // ── SCENE 2: AI AGENT CALLING — SIMULATED (4 -> 18s) ──────────────────────
  {
    id: "c1_guard", dur: 2.5, kind: "desktop", shot: path.join(DESK_DIR, "06_team_dir.png"),
    theme: "cobalt", badge: "SIMULATED CALL · DRY RUN", h1: "AGENT CALLS.", h2: "YOU DON'T.",
    h2bg: "#c8ff3e", cap: "Checks consent & IST window (10:00–18:00) before dialing.",
    z0: 1.0, z1: 1.09, fx: 0.76, fy: 0.75,
  },
  {
    id: "c2_turn1", dur: 2.5, kind: "desktop", shot: path.join(DESK_DIR, "06_call_transcript.png"),
    theme: "dark", badge: "SIMULATED CALL · #18", h1: "KARAN JOSHI", h2: "CHECK-IN LIVE",
    h2bg: "#c8ff3e", cap: "Simulated HMAC-signed webhook call · dry_run mode.",
    chat: [
      { who: "ai", text: "Morning Karan! What did you wrap up yesterday?" },
    ],
    z0: 1.0, z1: 1.07, fx: 0.38, fy: 0.48,
  },
  {
    id: "c3_turn2", dur: 2.5, kind: "desktop", shot: path.join(DESK_DIR, "06_call_transcript.png"),
    theme: "cobalt", badge: "SIMULATED CALL · #18", h1: "REAL", h2: "DIALOGUE",
    h2bg: "#ffd83d", cap: "Short natural check-in — no Slack chasing.",
    chat: [
      { who: "ai", text: "What did you wrap up yesterday?" },
      { who: "you", text: "Completed webhook retry middleware." },
    ],
    z0: 1.02, z1: 1.09, fx: 0.38, fy: 0.52,
  },
  {
    id: "c4_turn3", dur: 2.5, kind: "desktop", shot: path.join(DESK_DIR, "06_call_transcript.png"),
    theme: "dark", badge: "BLOCKER SPOTTED", h1: "ANY", h2: "BLOCKERS?",
    h2bg: "#ff5545", cap: "Agent catches the real blocker straight from Karan's reply.",
    chat: [
      { who: "ai", text: "Any blockers slowing you down?" },
      { who: "you", text: "Waiting on staging Redis creds from DevOps." },
    ],
    z0: 1.03, z1: 1.11, fx: 0.40, fy: 0.56,
  },
  {
    id: "c5_extract", dur: 4.0, kind: "desktop", shot: path.join(DESK_DIR, "06_call_transcript.png"),
    theme: "lime", badge: "TRANSCRIPT → UPDATE", h1: "AUTO", h2: "EXTRACTED.",
    h2bg: "#2b2eff", cap: "Rule-based extractor converts raw talk into structured fields.",
    chat: [
      { who: "ai", text: "status: completed · blocker: Redis creds" },
    ],
    z0: 1.04, z1: 1.13, fx: 0.72, fy: 0.56,
  },

  // ── SCENE 3: REAL-TIME ON MOBILE WEB (18 -> 36s, iPhone frame!) ───────────
  {
    id: "m1_brief", dur: 2.5, kind: "phone", shot: path.join(MOB_DIR, "mob_brief.png"),
    theme: "light", badge: "MOBILE WEB · 390×844", h1: "OPEN ON", h2: "YOUR PHONE.",
    h2bg: "#c8ff3e", cap: "Real responsive web UI — zero native app needed.",
    z0: 1.0, z1: 1.06, fx: 0.5, fy: 0.5,
  },
  {
    id: "m2_listen", dur: 2.0, kind: "phone", shot: path.join(MOB_DIR, "mob_listen.png"),
    theme: "cobalt", badge: "VOICE → RECEIPTS", h1: "MIC", h2: "LIVE.",
    h2bg: "#c8ff3e", cap: "Tap once or type — answers straight from SQLite.",
    chat: [{ who: "sys", text: "Listening…" }],
    z0: 1.0, z1: 1.07, fx: 0.5, fy: 0.55,
  },
  {
    id: "m3_q1_type", dur: 2.0, kind: "phone", shot: path.join(MOB_DIR, "mob_q1_typed.png"),
    theme: "dark", badge: "LIVE QUESTION", h1: "ASK", h2: "ANYTHING.",
    h2bg: "#ffd83d", cap: "What is blocking Rahul and Priya?",
    chat: [{ who: "you", text: "What is blocking Rahul and Priya?" }],
    z0: 1.0, z1: 1.07, fx: 0.5, fy: 0.55,
  },
  {
    id: "m4_think", dur: 2.0, kind: "phone", shot: path.join(MOB_DIR, "mob_thinking.png"),
    theme: "dark", badge: "FASTAPI LIVE", h1: "SCANNING", h2: "UPDATES…",
    h2bg: "#ffd83d", cap: "Cross-checking blockers & dependencies in real time.",
    chat: [{ who: "sys", text: "Cross-checking 18 updates…" }],
    z0: 1.02, z1: 1.09, fx: 0.5, fy: 0.55,
  },
  {
    id: "m5_q1_reply", dur: 2.5, kind: "phone", shot: path.join(MOB_DIR, "mob_q1_reply.png"),
    theme: "lime", badge: "LIVE REPLY", h1: "6 UPDATES", h2: "CITED.",
    h2bg: "#0e0f12", cap: "Priya Nair & Rahul Mehta — quotes pulled immediately.",
    chat: [{ who: "ai", text: "Priya & Rahul · 6 updates on screen." }],
    z0: 1.0, z1: 1.07, fx: 0.5, fy: 0.58,
  },
  {
    id: "m6_q2_reply", dur: 3.0, kind: "phone", shot: path.join(MOB_DIR, "mob_q2_reply.png"),
    theme: "cobalt", badge: "FOLLOW-UP LIVE", h1: "ARJUN:", h2: "TEST CREDS.",
    h2bg: "#ff5545", cap: "Ask a follow-up — instant answer from Arjun's 3 updates.",
    chat: [
      { who: "you", text: "What about Arjun?" },
      { who: "ai", text: "3 updates — blocked on test credentials." },
    ],
    z0: 1.0, z1: 1.08, fx: 0.5, fy: 0.60,
  },
  {
    id: "m7_mob_call", dur: 4.0, kind: "phone", shot: path.join(MOB_DIR, "mob_call.png"),
    theme: "light", badge: "MOBILE CALL VIEW", h1: "TALK →", h2: "SIGNAL.",
    h2bg: "#24d18e", cap: "Standly converts standup talk into structured briefs — right on mobile.",
    z0: 1.0, z1: 1.08, fx: 0.5, fy: 0.52,
  },

  // ── SCENE 4: RESULT / PROOF — SAMPLE DATA (36 -> 48s) ──────────────────────
  {
    id: "p1_loop", dur: 3.0, kind: "stat", theme: "dark", badge: "SAMPLE DATA · DEC 16",
    big: "2-DAY", bigSub: "HIDDEN LOOP CAUGHT", accent: "#ff5545",
    detail: "Rahul Mehta ↔ Priya Nair · updates #13 & #14 cited verbatim",
    shot: path.join(DESK_DIR, "05_item_conflict.png"),
    z0: 1.0, z1: 1.08, fx: 0.5, fy: 0.5,
  },
  {
    id: "p2_blocker", dur: 2.5, kind: "stat", theme: "lime", badge: "SAMPLE DATA · DEC 14–16",
    big: "3 / 5", bigSub: "DAYS ARJUN STUCK ON TEST CREDS", accent: "#2b2eff",
    detail: "3 blockers across 5 of 12 updates · 2 high-priority items surfaced",
    shot: path.join(DESK_DIR, "02_brief_dec16.png"),
    z0: 1.0, z1: 1.07, fx: 0.5, fy: 0.5,
  },
  {
    id: "p3_before", dur: 2.5, kind: "desktop", shot: path.join(DESK_DIR, "05_item_verify_before.png"),
    theme: "light", badge: "BEFORE CLICK", h1: "NOT", h2: "AUTO-VERIFIED.",
    h2bg: "#ffd83d", cap: "Reported status stays separate until a human checks it.",
    z0: 1.0, z1: 1.09, fx: 0.76, fy: 0.79,
  },
  {
    id: "p4_after", dur: 4.0, kind: "desktop", shot: path.join(DESK_DIR, "05_item_verify_after.png"),
    theme: "dark", badge: "AFTER CLICK · VERIFIED", h1: "HUMAN", h2: "VERIFIED ✓",
    h2bg: "#24d18e", cap: "One click flips Rahul Mehta to verified — Priya stays pending.",
    z0: 1.03, z1: 1.13, fx: 0.76, fy: 0.79,
  },

  // ── SCENE 5: RBAC FLEX (48 -> 57s) ─────────────────────────────────────────
  {
    id: "r1_exec", dur: 3.0, kind: "desktop", shot: path.join(DESK_DIR, "07_exec_overview.png"),
    theme: "lime", badge: "C-LEVEL CLEARANCE", h1: "15 / 15", h2: "USERS VISIBLE",
    h2bg: "#24d18e", cap: "Executives see all 6 defined roles & org-wide blockers.",
    z0: 1.0, z1: 1.06, fx: 0.5, fy: 0.45,
  },
  {
    id: "r2_access", dur: 3.0, kind: "desktop", shot: path.join(DESK_DIR, "07_access_roles.png"),
    theme: "cobalt", badge: "SQLITE RBAC", h1: "LIVE", h2: "ROLE POLICY",
    h2bg: "#c8ff3e", cap: "Create roles & toggle 15 permissions at runtime — no code edits.",
    z0: 1.05, z1: 1.0, fx: 0.5, fy: 0.52,
  },
  {
    id: "r3_team", dur: 3.0, kind: "desktop", shot: path.join(DESK_DIR, "07_team_scoped.png"),
    theme: "dark", badge: "TEAM CLEARANCE", h1: "1 / 15", h2: "SELF-SCOPE ONLY",
    h2bg: "#ff5545", cap: "Same app, different clearance — 14 users hidden for Divya Rao.",
    z0: 1.0, z1: 1.1, fx: 0.42, fy: 0.25,
  },

  // ── SCENE 6: CTA (57 -> 64s) ───────────────────────────────────────────────
  {
    id: "cta", dur: 7.0, kind: "cta", theme: "lime",
    z0: 1.0, z1: 1.04, fx: 0.5, fy: 0.5,
  },
];

// Sanity check duration === 64.0s
const SUM = CLIPS.reduce((a, c) => a + c.dur, 0);
if (Math.abs(SUM - TOTAL) > 1e-6) {
  throw new Error(`Duration mismatch: ${SUM} != ${TOTAL}`);
}

const THEMES = {
  dark: { bg: "#0e0f12", fg: "#fbfbf8", dot: "rgba(200,255,62,0.12)", shadow: "#c8ff3e", border: "#fbfbf8", prog: "#c8ff3e", capBg: "#fbfbf8", capFg: "#0e0f12", capStep: "#2b2eff" },
  lime: { bg: "#c8ff3e", fg: "#0e0f12", dot: "rgba(14,15,18,0.11)", shadow: "#0e0f12", border: "#0e0f12", prog: "#0e0f12", capBg: "#0e0f12", capFg: "#fbfbf8", capStep: "#c8ff3e" },
  cobalt: { bg: "#2b2eff", fg: "#fbfbf8", dot: "rgba(255,255,255,0.14)", shadow: "#0e0f12", border: "#fbfbf8", prog: "#c8ff3e", capBg: "#0e0f12", capFg: "#fbfbf8", capStep: "#c8ff3e" },
  light: { bg: "#fbfbf8", fg: "#0e0f12", dot: "rgba(14,15,18,0.09)", shadow: "#0e0f12", border: "#0e0f12", prog: "#2b2eff", capBg: "#0e0f12", capFg: "#fbfbf8", capStep: "#c8ff3e" },
};

function fgFor(bg) {
  return ["#c8ff3e", "#ffd83d", "#24d18e", "#fbfbf8", "#e7e9df"].includes(bg.toLowerCase()) ? "#0e0f12" : "#fbfbf8";
}

function imgUri(fullPath) {
  return "data:image/png;base64," + fs.readFileSync(fullPath).toString("base64");
}

function esc(s) {
  return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function renderChat(chat) {
  if (!chat || !chat.length) return "";
  return `<div class="chat">${chat.map((m) => {
    if (m.who === "you") return `<div class="bubble you"><span>YOU</span>${esc(m.text)}</div>`;
    if (m.who === "ai") return `<div class="bubble ai"><span>STANDLY</span>${esc(m.text)}</div>`;
    return `<div class="bubble sys"><span class="eq"><i></i><i></i><i></i><i></i></span>${esc(m.text)}</div>`;
  }).join("")}</div>`;
}

function buildHtml(clip, idx, total, w, h) {
  const isV = h > w;
  const t = THEMES[clip.theme || "dark"];
  const elapsed = CLIPS.slice(0, idx + 1).reduce((a, c) => a + c.dur, 0);
  const pct = ((elapsed / TOTAL) * 100).toFixed(2);

  if (clip.kind === "cta") {
    const desk = imgUri(path.join(DESK_DIR, "02_brief_dec16.png"));
    const phone = imgUri(path.join(MOB_DIR, "mob_q1_reply.png"));
    return `<!doctype html><html><head><meta charset="utf-8"><style>
      *{box-sizing:border-box;margin:0;padding:0}
      body{
        width:${w}px;height:${h}px;overflow:hidden;background:#0e0f12;color:#fbfbf8;
        font-family:"Segoe UI","Arial Black",system-ui,sans-serif;
        background-image:radial-gradient(rgba(200,255,62,0.14) 2px,transparent 2px);background-size:28px 28px;
        display:flex;flex-direction:${isV ? "column" : "row"};align-items:center;justify-content:center;
        gap:${isV ? 48 : 64}px;padding:${isV ? "80px 56px" : "60px 80px"};
      }
      .copy{display:flex;flex-direction:column;align-items:${isV ? "center" : "flex-start"};text-align:${isV ? "center" : "left"};gap:22px;max-width:${isV ? "100%" : "680px"}}
      .pill{background:#c8ff3e;color:#0e0f12;border:3px solid #fbfbf8;box-shadow:5px 5px 0 #2b2eff;border-radius:999px;padding:10px 24px;font-family:"Consolas",monospace;font-size:${isV ? 22 : 20}px;font-weight:700;letter-spacing:0.06em}
      .brand{font-size:${isV ? 128 : 124}px;font-weight:900;letter-spacing:-0.055em;line-height:0.92}
      .tag{background:#c8ff3e;color:#0e0f12;border:4px solid #0e0f12;box-shadow:8px 8px 0 #ff5545;border-radius:16px;padding:10px 26px;font-size:${isV ? 42 : 44}px;font-weight:900;letter-spacing:-0.02em}
      .cmd{font-family:"Consolas",monospace;font-size:${isV ? 26 : 24}px;background:#1b1d24;border:3px solid #c8ff3e;color:#c8ff3e;padding:14px 24px;border-radius:14px;font-weight:700}
      .note{font-size:${isV ? 24 : 22}px;color:#cfd2c7;font-weight:600}
      .visuals{display:flex;align-items:center;gap:28px;position:relative}
      .desk{width:${isV ? 640 : 620}px;border-radius:20px;overflow:hidden;border:4px solid #fbfbf8;box-shadow:10px 10px 0 #2b2eff;background:#fff}
      .desk img,.phone img{display:block;width:100%;height:auto}
      .phone{width:${isV ? 260 : 250}px;border-radius:36px;padding:10px;background:#0e0f12;border:4px solid #c8ff3e;box-shadow:8px 8px 0 #ff5545}
      .screen{border-radius:26px;overflow:hidden;background:#fff}
    </style></head><body>
      <div class="copy">
        <div class="pill">OPEN SOURCE · RUNS OFFLINE</div>
        <div class="brand">Standly</div>
        <div class="tag">PROGRESS. NO MEETING.</div>
        <div class="cmd">python demo/run_demo.py</div>
        <div class="note">FastAPI · SQLite · Next.js 14 · Bolna AI<br>Zero API keys required for dry-run demo.</div>
      </div>
      <div class="visuals">
        <div class="desk"><img src="${desk}"/></div>
        <div class="phone"><div class="screen"><img src="${phone}"/></div></div>
      </div>
    </body></html>`;
  }

  if (clip.kind === "stat") {
    const uri = imgUri(clip.shot);
    return `<!doctype html><html><head><meta charset="utf-8"><style>
      *{box-sizing:border-box;margin:0;padding:0}
      body{
        width:${w}px;height:${h}px;overflow:hidden;background:${t.bg};color:${t.fg};
        font-family:"Segoe UI","Arial Black",system-ui,sans-serif;
        background-image:radial-gradient(${t.dot} 2px,transparent 2px);background-size:26px 26px;
        display:flex;flex-direction:column;align-items:center;justify-content:center;
        padding:${isV ? "72px 54px" : "48px 72px"};gap:${isV ? 34 : 24}px;text-align:center;
      }
      .prog{position:fixed;top:0;left:0;height:11px;width:${pct}%;background:${t.prog}}
      .badge{background:${clip.accent};color:${fgFor(clip.accent)};border:3px solid ${t.border};box-shadow:5px 5px 0 ${t.shadow};border-radius:999px;padding:10px 24px;font-family:"Consolas",monospace;font-size:${isV ? 24 : 20}px;font-weight:700;letter-spacing:0.06em}
      .big{font-size:${isV ? 210 : 190}px;font-weight:900;letter-spacing:-0.06em;line-height:0.88;color:${clip.theme === "dark" ? "#c8ff3e" : "#0e0f12"}}
      .sub{font-size:${isV ? 52 : 48}px;font-weight:900;background:${clip.accent};color:${fgFor(clip.accent)};border:4px solid #0e0f12;box-shadow:7px 7px 0 ${t.shadow};padding:10px 28px;border-radius:16px}
      .detail{font-size:${isV ? 30 : 26}px;font-weight:700;max-width:${isV ? "920px" : "1100px"};line-height:1.3}
      .shot{width:${isV ? 920 : 940}px;border-radius:22px;overflow:hidden;border:4px solid ${t.border};box-shadow:10px 10px 0 ${clip.accent};background:#fff;margin-top:8px}
      .shot img{display:block;width:100%;height:auto}
    </style></head><body>
      <div class="prog"></div>
      <div class="badge">${esc(clip.badge)}</div>
      <div class="big">${esc(clip.big)}</div>
      <div class="sub">${esc(clip.bigSub)}</div>
      <div class="detail">${esc(clip.detail)}</div>
      <div class="shot"><img src="${uri}"/></div>
    </body></html>`;
  }

  const uri = imgUri(clip.shot);
  const h2fg = fgFor(clip.h2bg);

  if (clip.kind === "phone") {
    // Sleek iPhone frame with Dynamic Island displaying REAL 390x844 mobile web screenshots!
    if (isV) {
      return `<!doctype html><html><head><meta charset="utf-8"><style>
        *{box-sizing:border-box;margin:0;padding:0}
        body{
          width:1080px;height:1920px;overflow:hidden;background:${t.bg};color:${t.fg};
          font-family:"Segoe UI",system-ui,sans-serif;
          background-image:radial-gradient(${t.dot} 2px,transparent 2px);background-size:26px 26px;
          display:flex;flex-direction:column;justify-content:space-between;align-items:center;
          padding:58px 48px 66px;
        }
        .prog{position:fixed;top:0;left:0;height:12px;width:${pct}%;background:${t.prog}}
        .top{width:100%;display:flex;flex-direction:column;align-items:center;text-align:center;gap:14px}
        .badge{background:${t.shadow};color:${fgFor(t.shadow)};border:3px solid ${t.border};border-radius:999px;padding:9px 22px;font-family:"Consolas",monospace;font-size:22px;font-weight:700;letter-spacing:0.06em}
        .h1{font-size:74px;font-weight:900;line-height:0.96;letter-spacing:-0.04em}
        .h2{display:inline-block;background:${clip.h2bg};color:${h2fg};border:4px solid #0e0f12;box-shadow:6px 6px 0 #0e0f12;border-radius:14px;padding:6px 22px;font-size:50px;font-weight:900;letter-spacing:-0.03em}
        .phone-wrap{position:relative;display:flex;flex-direction:column;align-items:center;gap:20px}
        .phone{
          width:520px;border-radius:58px;padding:14px;background:#0e0f12;
          border:4px solid ${clip.theme === "dark" ? "#c8ff3e" : "#0e0f12"};
          box-shadow:14px 14px 0 ${clip.theme === "lime" ? "#0e0f12" : "#c8ff3e"};
          position:relative;
        }
        .island{position:absolute;top:24px;left:50%;transform:translateX(-50%);width:130px;height:30px;background:#0e0f12;border-radius:999px;z-index:5}
        .screen{border-radius:44px;overflow:hidden;background:#fbfbf8;aspect-ratio:390/844;display:flex;align-items:flex-start}
        .screen img{display:block;width:100%;height:auto}
        .chat{display:flex;flex-direction:column;gap:12px;width:940px}
        .bubble{padding:14px 22px;border-radius:18px;border:3px solid #0e0f12;box-shadow:5px 5px 0 #0e0f12;font-size:26px;font-weight:800;display:flex;align-items:center;gap:12px}
        .bubble.you{background:#2b2eff;color:#fff;align-self:flex-end}
        .bubble.ai{background:#c8ff3e;color:#0e0f12;align-self:flex-start}
        .bubble.sys{background:#0e0f12;color:#ffd83d;align-self:center;font-family:"Consolas",monospace;font-size:22px}
        .bubble span:first-child{font-family:"Consolas",monospace;font-size:16px;padding:3px 9px;border-radius:7px;background:rgba(0,0,0,0.2)}
        .bubble.ai span:first-child{background:#0e0f12;color:#c8ff3e}
        .eq{display:inline-flex;gap:3px;height:18px;align-items:center}.eq i{width:4px;background:#c8ff3e;border-radius:2px;display:block}
        .eq i:nth-child(1){height:8px}.eq i:nth-child(2){height:18px}.eq i:nth-child(3){height:11px}.eq i:nth-child(4){height:16px}
        .cap{width:100%;background:${t.capBg};color:${t.capFg};border-radius:24px;border:4px solid #0e0f12;box-shadow:8px 8px 0 ${clip.theme === "dark" ? "#c8ff3e" : "#ff5545"};padding:22px 28px;font-size:30px;font-weight:800;text-align:center;line-height:1.25}
      </style></head><body>
        <div class="prog"></div>
        <div class="top">
          <div class="badge">${esc(clip.badge)}</div>
          <div class="h1">${esc(clip.h1)}</div>
          <div class="h2">${esc(clip.h2)}</div>
        </div>
        <div class="phone-wrap">
          <div class="phone">
            <div class="island"></div>
            <div class="screen"><img src="${uri}"/></div>
          </div>
          ${renderChat(clip.chat)}
        </div>
        <div class="cap">${esc(clip.cap)}</div>
      </body></html>`;
    }
    // Landscape phone showcase
    return `<!doctype html><html><head><meta charset="utf-8"><style>
      *{box-sizing:border-box;margin:0;padding:0}
      body{
        width:1920px;height:1080px;overflow:hidden;background:${t.bg};color:${t.fg};
        font-family:"Segoe UI",system-ui,sans-serif;
        background-image:radial-gradient(${t.dot} 2px,transparent 2px);background-size:26px 26px;
        display:grid;grid-template-columns:1fr 560px;gap:60px;padding:46px 96px;align-items:center;
      }
      .prog{position:fixed;top:0;left:0;height:10px;width:${pct}%;background:${t.prog}}
      .left{display:flex;flex-direction:column;justify-content:center;gap:28px;min-width:0}
      .badge{align-self:flex-start;background:${t.shadow};color:${fgFor(t.shadow)};border:3px solid ${t.border};border-radius:999px;padding:9px 22px;font-family:"Consolas",monospace;font-size:20px;font-weight:700;letter-spacing:0.06em}
      .h1{font-size:102px;font-weight:900;line-height:0.94;letter-spacing:-0.045em}
      .h2{display:inline-block;align-self:flex-start;background:${clip.h2bg};color:${h2fg};border:4px solid #0e0f12;box-shadow:8px 8px 0 #0e0f12;border-radius:16px;padding:10px 28px;font-size:58px;font-weight:900;letter-spacing:-0.03em}
      .chat{display:flex;flex-direction:column;gap:14px;max-width:860px}
      .bubble{padding:16px 24px;border-radius:20px;border:3.5px solid #0e0f12;box-shadow:6px 6px 0 #0e0f12;font-size:26px;font-weight:800;display:flex;align-items:center;gap:12px}
      .bubble.you{background:#2b2eff;color:#fff;align-self:flex-start}
      .bubble.ai{background:#c8ff3e;color:#0e0f12;align-self:flex-start}
      .bubble.sys{background:#0e0f12;color:#ffd83d;font-family:"Consolas",monospace;font-size:22px;align-self:flex-start}
      .bubble span:first-child{font-family:"Consolas",monospace;font-size:16px;padding:3px 9px;border-radius:7px;background:rgba(0,0,0,0.2)}
      .bubble.ai span:first-child{background:#0e0f12;color:#c8ff3e}
      .eq{display:inline-flex;gap:3px;height:18px;align-items:center}.eq i{width:4px;background:#c8ff3e;border-radius:2px;display:block}
      .eq i:nth-child(1){height:8px}.eq i:nth-child(2){height:18px}.eq i:nth-child(3){height:11px}.eq i:nth-child(4){height:16px}
      .cap{max-width:860px;background:${t.capBg};color:${t.capFg};border-radius:22px;border:4px solid #0e0f12;box-shadow:8px 8px 0 ${clip.theme === "dark" ? "#c8ff3e" : "#ff5545"};padding:22px 28px;font-size:28px;font-weight:800;line-height:1.3}
      .right{display:flex;justify-content:center;align-items:center}
      .phone{
        width:440px;border-radius:54px;padding:12px;background:#0e0f12;
        border:4px solid ${clip.theme === "dark" ? "#c8ff3e" : "#0e0f12"};
        box-shadow:14px 14px 0 ${clip.theme === "lime" ? "#0e0f12" : "#c8ff3e"};
        position:relative;
      }
      .island{position:absolute;top:22px;left:50%;transform:translateX(-50%);width:112px;height:26px;background:#0e0f12;border-radius:999px;z-index:5}
      .screen{border-radius:42px;overflow:hidden;background:#fbfbf8;aspect-ratio:390/844}
      .screen img{display:block;width:100%;height:auto}
    </style></head><body>
      <div class="prog"></div>
      <div class="left">
        <div class="badge">${esc(clip.badge)}</div>
        <div class="h1">${esc(clip.h1)}</div>
        <div class="h2">${esc(clip.h2)}</div>
        ${renderChat(clip.chat)}
        <div class="cap">${esc(clip.cap)}</div>
      </div>
      <div class="right">
        <div class="phone">
          <div class="island"></div>
          <div class="screen"><img src="${uri}"/></div>
        </div>
      </div>
    </body></html>`;
  }

  // Desktop shot card (both Vertical & Landscape, zero right-edge clipping!)
  if (isV) {
    return `<!doctype html><html><head><meta charset="utf-8"><style>
      *{box-sizing:border-box;margin:0;padding:0}
      body{
        width:1080px;height:1920px;overflow:hidden;background:${t.bg};color:${t.fg};
        font-family:"Segoe UI",system-ui,sans-serif;
        background-image:radial-gradient(${t.dot} 2px,transparent 2px);background-size:26px 26px;
        display:flex;flex-direction:column;justify-content:space-between;
        padding:64px 50px 76px;
      }
      .prog{position:fixed;top:0;left:0;height:12px;width:${pct}%;background:${t.prog}}
      .top{display:flex;flex-direction:column;align-items:flex-start;gap:16px}
      .badge{background:${t.shadow};color:${fgFor(t.shadow)};border:3px solid ${t.border};border-radius:999px;padding:9px 22px;font-family:"Consolas",monospace;font-size:21px;font-weight:700;letter-spacing:0.06em}
      .h1{font-size:80px;font-weight:900;line-height:0.95;letter-spacing:-0.04em}
      .h2{display:inline-block;background:${clip.h2bg};color:${h2fg};border:4px solid #0e0f12;box-shadow:6px 6px 0 #0e0f12;border-radius:14px;padding:8px 22px;font-size:50px;font-weight:900;letter-spacing:-0.03em}
      .mid{display:flex;flex-direction:column;gap:22px;width:100%}
      .frame{width:100%;border-radius:24px;overflow:hidden;border:4px solid ${t.border};box-shadow:10px 10px 0 ${t.shadow};background:#fff}
      .chrome{height:40px;background:#0e0f12;color:#c8ff3e;display:flex;align-items:center;justify-content:space-between;padding:0 18px;font-family:"Consolas",monospace;font-size:17px;font-weight:700}
      .dots{display:flex;gap:8px}.dots b{width:12px;height:12px;border-radius:50%;display:block}
      .frame img{display:block;width:100%;height:auto}
      .chat{display:flex;flex-direction:column;gap:14px}
      .bubble{padding:16px 22px;border-radius:20px;border:3.5px solid #0e0f12;box-shadow:5px 5px 0 #0e0f12;font-size:27px;font-weight:800;display:flex;align-items:center;gap:12px}
      .bubble.you{background:#2b2eff;color:#fff;align-self:flex-end;max-width:94%}
      .bubble.ai{background:#c8ff3e;color:#0e0f12;align-self:flex-start;max-width:94%}
      .bubble span:first-child{font-family:"Consolas",monospace;font-size:16px;padding:3px 9px;border-radius:7px;background:rgba(0,0,0,0.2);flex-shrink:0}
      .bubble.ai span:first-child{background:#0e0f12;color:#c8ff3e}
      .cap{background:${t.capBg};color:${t.capFg};border-radius:24px;border:4px solid #0e0f12;box-shadow:8px 8px 0 ${clip.theme === "dark" ? "#c8ff3e" : "#ff5545"};padding:26px 30px;font-size:32px;font-weight:800;line-height:1.28}
    </style></head><body>
      <div class="prog"></div>
      <div class="top">
        <div class="badge">${esc(clip.badge)}</div>
        <div class="h1">${esc(clip.h1)}</div>
        <div class="h2">${esc(clip.h2)}</div>
      </div>
      <div class="mid">
        <div class="frame">
          <div class="chrome"><span class="dots"><b style="background:#ff5545"></b><b style="background:#ffd83d"></b><b style="background:#24d18e"></b></span><span>standly · real capture</span></div>
          <img src="${uri}"/>
        </div>
        ${renderChat(clip.chat)}
      </div>
      <div class="cap">${esc(clip.cap)}</div>
    </body></html>`;
  }

  return `<!doctype html><html><head><meta charset="utf-8"><style>
    *{box-sizing:border-box;margin:0;padding:0}
    body{
      width:1920px;height:1080px;overflow:hidden;background:${t.bg};color:${t.fg};
      font-family:"Segoe UI",system-ui,sans-serif;
      background-image:radial-gradient(${t.dot} 2px,transparent 2px);background-size:24px 24px;
      display:grid;grid-template-columns:540px 1fr;gap:42px;padding:44px 48px;align-items:center;
    }
    .prog{position:fixed;top:0;left:0;height:10px;width:${pct}%;background:${t.prog}}
    .left{display:flex;flex-direction:column;justify-content:space-between;height:984px;padding:14px 0;min-width:0}
    .top{display:flex;flex-direction:column;align-items:flex-start;gap:18px}
    .badge{background:${t.shadow};color:${fgFor(t.shadow)};border:3px solid ${t.border};border-radius:999px;padding:8px 20px;font-family:"Consolas",monospace;font-size:18px;font-weight:700;letter-spacing:0.06em}
    .h1{font-size:74px;font-weight:900;line-height:0.95;letter-spacing:-0.04em}
    .h2{display:inline-block;background:${clip.h2bg};color:${h2fg};border:4px solid #0e0f12;box-shadow:6px 6px 0 #0e0f12;border-radius:14px;padding:8px 22px;font-size:40px;font-weight:900;letter-spacing:-0.03em}
    .chat{display:flex;flex-direction:column;gap:12px}
    .bubble{padding:14px 20px;border-radius:18px;border:3px solid #0e0f12;box-shadow:5px 5px 0 #0e0f12;font-size:21px;font-weight:800;display:flex;align-items:flex-start;gap:10px;line-height:1.25}
    .bubble.you{background:#2b2eff;color:#fff}
    .bubble.ai{background:#c8ff3e;color:#0e0f12}
    .bubble span:first-child{font-family:"Consolas",monospace;font-size:14px;padding:3px 8px;border-radius:6px;background:rgba(0,0,0,0.22);flex-shrink:0;margin-top:2px}
    .bubble.ai span:first-child{background:#0e0f12;color:#c8ff3e}
    .cap{background:${t.capBg};color:${t.capFg};border-radius:22px;border:4px solid #0e0f12;box-shadow:7px 7px 0 ${clip.theme === "dark" ? "#c8ff3e" : "#ff5545"};padding:22px 26px;font-size:24px;font-weight:800;line-height:1.32}
    .right{display:flex;justify-content:center;align-items:center;min-width:0}
    .frame{width:100%;max-width:1224px;border-radius:24px;overflow:hidden;border:4px solid ${t.border};box-shadow:10px 10px 0 ${t.shadow};background:#fff}
    .chrome{height:38px;background:#0e0f12;color:#c8ff3e;display:flex;align-items:center;justify-content:space-between;padding:0 18px;font-family:"Consolas",monospace;font-size:16px;font-weight:700}
    .dots{display:flex;gap:8px}.dots b{width:12px;height:12px;border-radius:50%;display:block}
    .frame img{display:block;width:100%;height:auto}
  </style></head><body>
    <div class="prog"></div>
    <div class="left">
      <div class="top">
        <div class="badge">${esc(clip.badge)}</div>
        <div class="h1">${esc(clip.h1)}</div>
        <div class="h2">${esc(clip.h2)}</div>
      </div>
      ${renderChat(clip.chat) || "<div></div>"}
      <div class="cap">${esc(clip.cap)}</div>
    </div>
    <div class="right">
      <div class="frame">
        <div class="chrome"><span class="dots"><b style="background:#ff5545"></b><b style="background:#ffd83d"></b><b style="background:#24d18e"></b></span><span>standly · real FastAPI + Next.js capture</span></div>
        <img src="${uri}"/>
      </div>
    </div>
  </body></html>`;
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
  close() {
    this.ws.close();
  }
}

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitForUrl(url, ms = 20000) {
  const start = Date.now();
  while (Date.now() - start < ms) {
    try {
      const r = await fetch(url);
      if (r.ok) return r;
    } catch {
      // retry
    }
    await sleep(200);
  }
  throw new Error(`Timed out waiting for ${url}`);
}

function ffmpeg(args, label) {
  return new Promise((res, rej) => {
    const p = spawn("ffmpeg", ["-y", "-hide_banner", "-loglevel", "error", ...args], { stdio: ["ignore", "pipe", "pipe"] });
    let err = "";
    p.stderr.on("data", (d) => (err += d.toString()));
    p.on("close", (rc) => (rc === 0 ? res() : rej(new Error(`ffmpeg ${label} (${rc}): ${err}`))));
  });
}

async function renderFormat(cdp, name, w, h, outFile, posterFile) {
  console.log(`\n=== Rendering AD ${name} (${w}x${h}) ===`);
  const fDir = path.join(__dirname, `ad_frames_${name}`);
  const sDir = path.join(__dirname, `ad_segs_${name}`);
  fs.mkdirSync(fDir, { recursive: true });
  fs.mkdirSync(sDir, { recursive: true });

  await cdp.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });

  const segs = [];
  for (let i = 0; i < CLIPS.length; i++) {
    const clip = CLIPS[i];
    const htmlPath = path.join(fDir, `${clip.id}.html`);
    const pngPath = path.join(fDir, `${clip.id}.png`);
    const segPath = path.join(sDir, `${String(i).padStart(2, "0")}_${clip.id}.mp4`);
    fs.writeFileSync(htmlPath, buildHtml(clip, i, CLIPS.length, w, h), "utf-8");

    await cdp.send("Page.navigate", { url: "file:///" + htmlPath.replace(/\\/g, "/") });
    await sleep(140);
    await cdp.send("Runtime.evaluate", { expression: "document.readyState", returnByValue: true });
    const { data } = await cdp.send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(pngPath, Buffer.from(data, "base64"));

    if (i === 0) {
      await ffmpeg(["-i", pngPath, "-q:v", "2", posterFile], `poster_${name}`);
    }

    const frames = Math.round(clip.dur * FPS);
    const dz = (clip.z1 - clip.z0) / Math.max(1, frames - 1);
    const zExpr = `${clip.z0.toFixed(4)}+(${dz.toFixed(6)})*on`;
    const xExpr = `max(0,min(iw-iw/zoom,(iw*${clip.fx.toFixed(3)})-(iw/zoom/2)))`;
    const yExpr = `max(0,min(ih-ih/zoom,(ih*${clip.fy.toFixed(3)})-(ih/zoom/2)))`;
    const vf = `scale=${w}:${h},zoompan=z='${zExpr}':x='${xExpr}':y='${yExpr}':d=${frames}:s=${w}x${h}:fps=${FPS},fade=t=in:st=0:d=0.06,format=yuv420p`;

    await ffmpeg(
      ["-loop", "1", "-i", pngPath, "-vf", vf, "-t", String(clip.dur), "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-r", String(FPS), segPath],
      clip.id
    );
    segs.push(segPath);
    console.log(`  [${name}] ${String(i + 1).padStart(2, "0")}/${CLIPS.length} ${clip.id} (${clip.dur}s)`);
  }

  const listFile = path.join(sDir, "concat.txt");
  fs.writeFileSync(listFile, segs.map((s) => `file '${s.replace(/\\/g, "/")}'`).join("\n"), "utf-8");

  await ffmpeg(
    [
      "-f", "concat", "-safe", "0", "-i", listFile,
      "-i", AUDIO,
      "-c:v", "libx264", "-preset", "medium", "-crf", "19", "-pix_fmt", "yuv420p",
      "-c:a", "aac", "-b:a", "192k", "-ar", "44100",
      "-shortest", "-movflags", "+faststart",
      outFile,
    ],
    `mux_${name}`
  );
  console.log(`Exported ${outFile}`);
}

async function main() {
  const prof = path.join(__dirname, "chrome_ad_prof");
  fs.mkdirSync(prof, { recursive: true });
  const chrome = spawn(
    CHROME,
    ["--no-sandbox", "--disable-setuid-sandbox", `--remote-debugging-port=${CDP_PORT}`, `--user-data-dir=${prof}`, "--disable-gpu", "--disable-dev-shm-usage", "--no-first-run", "about:blank"],
    { stdio: "ignore" }
  );
  try {
    const targets = await (await waitForUrl(`http://127.0.0.1:${CDP_PORT}/json/list`)).json();
    const pageTarget = targets.find((t) => t.type === "page") || targets[0];
    const cdp = new CDP(pageTarget.webSocketDebuggerUrl);
    await cdp.ready;
    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");

    await renderFormat(
      cdp, "vertical", 1080, 1920,
      path.join(OUT_DIR, "standly-ad-vertical-1080x1920.mp4"),
      path.join(OUT_DIR, "standly-ad-vertical-poster.jpg")
    );
    await renderFormat(
      cdp, "landscape", 1920, 1080,
      path.join(OUT_DIR, "standly-ad-landscape-1920x1080.mp4"),
      path.join(OUT_DIR, "standly-ad-landscape-poster.jpg")
    );
    cdp.close();
  } finally {
    try {
      chrome.kill("SIGTERM");
    } catch {
      // ignore
    }
  }
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
