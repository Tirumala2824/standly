// Renders crisp Neo-Studio Gen Z composite frames (exact Standly palette + real retina screenshots)
// for BOTH landscape (1920x1080) and vertical (1080x1920), then edits them into beat-synced
// 30fps MP4 videos with smooth zoompan motion, realtime conversation bubbles, and soundtrack.wav.

import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const OUT_DIR = path.resolve(__dirname, "..");
const SHOTS_DIR = path.join(__dirname, "shots");
const AUDIO = path.join(__dirname, "soundtrack.wav");

const CHROME = path.join(
  process.env.LOCALAPPDATA || "",
  "ms-playwright",
  "chromium_headless_shell-1255",
  "chrome-headless-shell-win64",
  "chrome-headless-shell.exe"
);

const FPS = 30;
const CDP_PORT = 9231;

// Exact 72.0s timeline aligned to soundtrack.wav CUT_TIMES & CONV_POPS.
const CLIPS = [
  {
    id: "s1_hook", dur: 4.0, shot: "05_item_conflict.png",
    tag: "HOOK · 01", tagBg: "#ff5545", tagFg: "#fff",
    headline: "NO 10AM STANDUP.", accent: "STILL CAUGHT THIS.", accentBg: "#c8ff3e",
    caption: "Two devs quietly waiting on each other for 2 days. Standly brought receipts.",
    mode: "in", focus: [0.5, 0.42], z0: 1.0, z1: 1.11,
  },
  {
    id: "s2a_login", dur: 3.0, shot: "01_login.png",
    tag: "AUTH · 02", tagBg: "#2b2eff", tagFg: "#fff",
    headline: "PICK YOUR LANE.", accent: "6 ROLES · SQLITE", accentBg: "#ffd83d",
    caption: "Real HMAC session cookie login backed by role policies in SQLite.",
    mode: "in", focus: [0.52, 0.45], z0: 1.0, z1: 1.06,
  },
  {
    id: "s2b_login_mgr", dur: 3.0, shot: "01b_login_mgr.png",
    tag: "AUTH · 02", tagBg: "#c8ff3e", tagFg: "#0e0f12",
    headline: "SIGN IN AS", accent: "ENGINEERING MANAGER", accentBg: "#b8beff",
    caption: "Each role unlocks only the routes, calls, and people it is cleared for.",
    mode: "in", focus: [0.76, 0.72], z0: 1.02, z1: 1.13,
  },
  {
    id: "s3a_dec14", dur: 2.5, shot: "02_brief_dec14.png",
    tag: "DAILY BRIEF · 03", tagBg: "#0e0f12", tagFg: "#c8ff3e",
    headline: "DEC 14", accent: "DAY 1 CHECK-IN", accentBg: "#e7e9df",
    caption: "Day 1 updates land straight from standup calls — no status meeting needed.",
    mode: "in", focus: [0.38, 0.36], z0: 1.0, z1: 1.05,
  },
  {
    id: "s3b_dec15", dur: 2.5, shot: "02_brief_dec15.png",
    tag: "DAILY BRIEF · 03", tagBg: "#0e0f12", tagFg: "#c8ff3e",
    headline: "DEC 15", accent: "BLOCKERS STACK", accentBg: "#ffd83d",
    caption: "Day 2 tracks what rolled over and flags recurring blockers automatically.",
    mode: "in", focus: [0.42, 0.38], z0: 1.0, z1: 1.06,
  },
  {
    id: "s3c_dec16", dur: 3.0, shot: "02_brief_dec16.png",
    tag: "DAILY BRIEF · 03", tagBg: "#c8ff3e", tagFg: "#0e0f12",
    headline: "ONE BRIEF.", accent: "ZERO MEETING.", accentBg: "#c8ff3e",
    caption: "By Dec 16: 3 blockers across 5 of 12 updates — 2 high-priority items surfaced.",
    mode: "out", focus: [0.5, 0.35], z0: 1.07, z1: 1.0,
  },
  // ── SCENE 4: REALTIME CONVERSATION (18.0 -> 32.0, 14s) ──────────────────────
  {
    id: "s4a_listen", dur: 2.0, shot: "03_conv_listening.png",
    tag: "LIVE CHAT · 04", tagBg: "#2b2eff", tagFg: "#fff",
    headline: "MIC LIVE.", accent: "REALTIME CONVERSATION", accentBg: "#c8ff3e",
    caption: "Tap Space or type — Standly listens and answers straight from SQLite.",
    chat: [{ who: "sys", text: "MIC LIVE · Waiting for your question…" }],
    mode: "in", focus: [0.76, 0.54], z0: 1.0, z1: 1.09,
  },
  {
    id: "s4b_q1_type", dur: 2.0, shot: "03_conv_q1_typed.png",
    tag: "LIVE CHAT · 04", tagBg: "#2b2eff", tagFg: "#fff",
    headline: "ASK THE", accent: "RECEIPTS.", accentBg: "#ffd83d",
    caption: "Type any blocker question — live against the team's daily updates.",
    chat: [{ who: "you", text: "What is blocking Rahul and Priya?" }],
    mode: "in", focus: [0.36, 0.68], z0: 1.02, z1: 1.11,
  },
  {
    id: "s4c_think", dur: 1.5, shot: "03_conv_thinking.png",
    tag: "LIVE CHAT · 04", tagBg: "#ffd83d", tagFg: "#0e0f12",
    headline: "SCANNING", accent: "18 UPDATES…", accentBg: "#ffd83d",
    caption: "Cross-checking commitments, blockers, and dependency links in real time.",
    chat: [
      { who: "you", text: "What is blocking Rahul and Priya?" },
      { who: "sys", text: "Cross-checking 18 updates on 16 Dec 2026…" },
    ],
    mode: "in", focus: [0.76, 0.52], z0: 1.02, z1: 1.1,
  },
  {
    id: "s4d_q1_reply", dur: 3.0, shot: "03_conv_q1_reply.png",
    tag: "LIVE CHAT · 04", tagBg: "#24d18e", tagFg: "#0e0f12",
    headline: "INSTANT REPLY.", accent: "CITED QUOTES.", accentBg: "#24d18e",
    caption: "Returns Priya & Rahul's 6 updates immediately with exact quotes on screen.",
    chat: [
      { who: "you", text: "What is blocking Rahul and Priya?" },
      { who: "ai", text: "Priya Nair & Rahul Mehta · 6 updates. Latest quotes are on screen." },
    ],
    mode: "out", focus: [0.5, 0.78], z0: 1.08, z1: 1.0,
  },
  {
    id: "s4e_q2_type", dur: 1.5, shot: "04_conv_q2_typed.png",
    tag: "LIVE CHAT · 04", tagBg: "#2b2eff", tagFg: "#fff",
    headline: "FOLLOW UP", accent: "ON THE FLY.", accentBg: "#c8ff3e",
    caption: "Keep the conversation going — ask about any teammate next.",
    chat: [
      { who: "ai", text: "Priya & Rahul · 6 updates." },
      { who: "you", text: "What about Arjun?" },
    ],
    mode: "in", focus: [0.36, 0.68], z0: 1.0, z1: 1.09,
  },
  {
    id: "s4f_q2_reply", dur: 4.0, shot: "04_conv_q2_reply.png",
    tag: "LIVE CHAT · 04", tagBg: "#24d18e", tagFg: "#0e0f12",
    headline: "ARJUN RAO:", accent: "TEST CREDS BLOCKER", accentBg: "#ff5545",
    caption: "Live answer: \"Regression did not start. Unable to start integration testing without test credentials.\"",
    chat: [
      { who: "you", text: "What about Arjun?" },
      { who: "ai", text: "Arjun Rao · 3 updates — blocked on test credentials." },
    ],
    mode: "in", focus: [0.5, 0.78], z0: 1.0, z1: 1.08,
  },
  // ── SCENE 5: EVIDENCE & HUMAN VERIFICATION (32.0 -> 44.0, 12s) ─────────────
  {
    id: "s5a_quotes", dur: 4.0, shot: "05_item_conflict.png",
    tag: "EVIDENCE · 05", tagBg: "#ff5545", tagFg: "#fff",
    headline: "NO VIBES.", accent: "JUST PROOF.", accentBg: "#c8ff3e",
    caption: "Every insight links straight to exact updates (#13 Rahul, #14 Priya) and calls.",
    mode: "in", focus: [0.46, 0.54], z0: 1.0, z1: 1.1,
  },
  {
    id: "s5b_before", dur: 4.0, shot: "05_item_verify_before.png",
    tag: "VERIFY · 05", tagBg: "#ffd83d", tagFg: "#0e0f12",
    headline: "BEFORE:", accent: "UNVERIFIED", accentBg: "#ffd83d",
    caption: "Standly never auto-verifies a dev's word. A human Tech Lead checks first.",
    mode: "in", focus: [0.76, 0.79], z0: 1.0, z1: 1.1,
  },
  {
    id: "s5c_after", dur: 4.0, shot: "05_item_verify_after.png",
    tag: "VERIFY · 05", tagBg: "#24d18e", tagFg: "#0e0f12",
    headline: "AFTER CLICK:", accent: "VERIFIED ✓", accentBg: "#24d18e",
    caption: "One click flips Rahul Mehta's commitment to verified — Priya stays pending.",
    mode: "in", focus: [0.76, 0.79], z0: 1.02, z1: 1.12,
  },
  // ── SCENE 6: DIRECTORY + CALL TRANSCRIPT (44.0 -> 55.0, 11s) ───────────────
  {
    id: "s6a_team", dur: 4.0, shot: "06_team_dir.png",
    tag: "GUARDRAILS · 06", tagBg: "#2b2eff", tagFg: "#fff",
    headline: "CONSENT + IST", accent: "CALL WINDOWS", accentBg: "#c8ff3e",
    caption: "Outbound Bolna AI calls check consent and IST hours (10:00–18:00) before dialing.",
    mode: "in", focus: [0.76, 0.75], z0: 1.0, z1: 1.08,
  },
  {
    id: "s6b_call", dur: 7.0, shot: "06_call_transcript.png",
    tag: "PIPELINE · 06", tagBg: "#0e0f12", tagFg: "#c8ff3e",
    headline: "CALL → TRANSCRIPT", accent: "→ SIGNAL", accentBg: "#24d18e",
    caption: "HMAC-signed webhook turns agent/user dialogue into structured updates via rules.",
    chat: [
      { who: "ai", text: "Any blockers slowing you down?" },
      { who: "you", text: "Waiting on staging Redis credentials from DevOps." },
    ],
    mode: "out", focus: [0.5, 0.52], z0: 1.08, z1: 1.0,
  },
  // ── SCENE 7: RBAC CLEARANCE (55.0 -> 64.0, 9s) ─────────────────────────────
  {
    id: "s7a_exec", dur: 3.0, shot: "07_exec_overview.png",
    tag: "RBAC · 07", tagBg: "#c8ff3e", tagFg: "#0e0f12",
    headline: "C-LEVEL VIEW:", accent: "15/15 USERS · 6/6 ROLES", accentBg: "#24d18e",
    caption: "Executives see full role coverage and high-priority blockers across the org.",
    mode: "in", focus: [0.5, 0.45], z0: 1.0, z1: 1.06,
  },
  {
    id: "s7b_access", dur: 3.0, shot: "07_access_roles.png",
    tag: "RBAC · 07", tagBg: "#0e0f12", tagFg: "#c8ff3e",
    headline: "LIVE POLICY", accent: "NO CODE EDITS", accentBg: "#b8beff",
    caption: "Create roles and toggle 15 permissions straight into SQLite at runtime.",
    mode: "out", focus: [0.5, 0.52], z0: 1.06, z1: 1.0,
  },
  {
    id: "s7c_team", dur: 3.0, shot: "07_team_scoped.png",
    tag: "RBAC · 07", tagBg: "#ff5545", tagFg: "#fff",
    headline: "TEAM ROLE:", accent: "1/15 USERS ONLY", accentBg: "#ffd83d",
    caption: "Same app, different clearance — 14 users hidden by role policy for Divya Rao.",
    mode: "in", focus: [0.42, 0.25], z0: 1.0, z1: 1.1,
  },
  // ── SCENE 8: OUTRO (64.0 -> 72.0, 8s) ──────────────────────────────────────
  {
    id: "s8_outro", dur: 8.0, outro: true,
    mode: "in", focus: [0.5, 0.5], z0: 1.0, z1: 1.04,
  },
];

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

function imgDataUri(filename) {
  const buf = fs.readFileSync(path.join(SHOTS_DIR, filename));
  return "data:image/png;base64," + buf.toString("base64");
}

function escHtml(s) {
  return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function buildHtml(clip, idx, total, width, height) {
  const isVert = height > width;
  const elapsed = CLIPS.slice(0, idx + 1).reduce((a, c) => a + c.dur, 0);
  const pct = Math.min(100, (elapsed / 72.0) * 100).toFixed(2);

  if (clip.outro) {
    const thumbBrief = imgDataUri("02_brief_dec16.png");
    const thumbItem = imgDataUri("05_item_conflict.png");
    return `<!doctype html><html><head><meta charset="utf-8"><style>
      *{box-sizing:border-box;margin:0;padding:0}
      body{
        width:${width}px;height:${height}px;overflow:hidden;
        background:#0e0f12;color:#fbfbf8;
        font-family:"Segoe UI","Arial Black",system-ui,sans-serif;
        display:flex;flex-direction:column;align-items:center;justify-content:center;
        padding:${isVert ? "80px 64px" : "60px 90px"};
        background-image:radial-gradient(rgba(200,255,62,0.12) 1.5px,transparent 1.5px);
        background-size:28px 28px;
      }
      .pill{
        display:inline-flex;align-items:center;gap:14px;
        background:#c8ff3e;color:#0e0f12;border:3px solid #fbfbf8;
        box-shadow:6px 6px 0 #2b2eff;border-radius:999px;
        padding:12px 28px;font-weight:900;font-size:${isVert ? 26 : 22}px;
        letter-spacing:0.08em;text-transform:uppercase;margin-bottom:${isVert ? 36 : 26}px;
      }
      .title{
        font-size:${isVert ? 128 : 118}px;font-weight:900;letter-spacing:-0.05em;line-height:0.95;
        text-align:center;color:#fbfbf8;margin-bottom:20px;
      }
      .sub{
        font-size:${isVert ? 42 : 40}px;font-weight:800;text-align:center;
        background:#c8ff3e;color:#0e0f12;padding:10px 26px;border-radius:14px;
        border:3px solid #0e0f12;box-shadow:6px 6px 0 #ff5545;
        margin-bottom:${isVert ? 54 : 38}px;
      }
      .thumbs{
        display:flex;gap:28px;flex-direction:${isVert ? "column" : "row"};
        align-items:center;justify-content:center;margin-bottom:${isVert ? 52 : 34}px;
      }
      .thumb{
        width:${isVert ? 780 : 520}px;border-radius:18px;overflow:hidden;
        border:4px solid #fbfbf8;box-shadow:8px 8px 0 #2b2eff;background:#fff;
      }
      .thumb img{display:block;width:100%;height:auto}
      .stack{
        font-family:"Consolas","Courier New",monospace;
        font-size:${isVert ? 24 : 21}px;color:#c8ff3e;letter-spacing:0.06em;
        text-align:center;margin-bottom:16px;font-weight:700;
      }
      .foot{
        font-size:${isVert ? 26 : 22}px;color:#cfd2c7;text-align:center;font-weight:600;
      }
    </style></head><body>
      <div class="pill">STANDLY · OFFLINE DEMO READY</div>
      <div class="title">Standly</div>
      <div class="sub">PROGRESS. NO MEETING.</div>
      <div class="thumbs">
        <div class="thumb"><img src="${thumbBrief}"/></div>
        <div class="thumb" style="box-shadow:8px 8px 0 #ff5545"><img src="${thumbItem}"/></div>
      </div>
      <div class="stack">FASTAPI · SQLITE · NEXT.JS 14 · BOLNA AI</div>
      <div class="foot">Run the full demo offline in under 30 seconds · zero API keys required</div>
    </body></html>`;
  }

  const shotUri = imgDataUri(clip.shot);
  const accentFg = ["#c8ff3e", "#ffd83d", "#24d18e", "#b8beff", "#e7e9df"].includes(clip.accentBg) ? "#0e0f12" : "#ffffff";

  const chatHtml = (clip.chat || [])
    .map((m) => {
      if (m.who === "you") {
        return `<div class="bubble you"><span class="brole">YOU</span>${escHtml(m.text)}</div>`;
      }
      if (m.who === "ai") {
        return `<div class="bubble ai"><span class="brole">STANDLY</span>${escHtml(m.text)}</div>`;
      }
      return `<div class="bubble sys"><span class="eq"><i></i><i></i><i></i><i></i></span>${escHtml(m.text)}</div>`;
    })
    .join("");

  if (isVert) {
    // 1080 x 1920 vertical editorial layout (Reels / Shorts / TikTok)
    return `<!doctype html><html><head><meta charset="utf-8"><style>
      *{box-sizing:border-box;margin:0;padding:0}
      body{
        width:1080px;height:1920px;overflow:hidden;
        background:#fbfbf8;color:#0e0f12;
        font-family:"Segoe UI",system-ui,sans-serif;
        background-image:radial-gradient(rgba(14,15,18,0.09) 1.5px,transparent 1.5px);
        background-size:26px 26px;
        display:flex;flex-direction:column;justify-content:space-between;
        padding:64px 52px 76px;
      }
      .prog{position:fixed;top:0;left:0;height:12px;width:${pct}%;background:#2b2eff;}
      .top{display:flex;flex-direction:column;gap:18px}
      .meta{display:flex;align-items:center;justify-content:space-between}
      .brand{display:inline-flex;align-items:center;gap:12px;font-weight:900;font-size:32px;letter-spacing:-0.03em}
      .logo{width:46px;height:46px;border-radius:12px;background:#c8ff3e;border:3px solid #0e0f12;box-shadow:3px 3px 0 #0e0f12;display:grid;place-items:center;font-size:22px;font-weight:900}
      .tag{
        background:${clip.tagBg};color:${clip.tagFg};
        border:3px solid #0e0f12;box-shadow:4px 4px 0 #0e0f12;
        border-radius:999px;padding:10px 22px;font-family:"Consolas",monospace;
        font-weight:700;font-size:22px;letter-spacing:0.06em;
      }
      .h1{font-size:74px;font-weight:900;line-height:0.98;letter-spacing:-0.04em;margin-top:8px}
      .accent{
        display:inline-block;margin-top:10px;padding:8px 22px;border-radius:14px;
        background:${clip.accentBg};color:${accentFg};
        border:4px solid #0e0f12;box-shadow:6px 6px 0 #0e0f12;
        font-size:52px;font-weight:900;letter-spacing:-0.03em;line-height:1.05;
      }
      .stage{
        position:relative;flex:1;display:flex;flex-direction:column;justify-content:center;gap:22px;
        margin:24px 0;
      }
      .frame{
        width:976px;border-radius:26px;overflow:hidden;
        border:4px solid #0e0f12;box-shadow:10px 10px 0 #0e0f12;background:#fff;
      }
      .chrome{
        height:44px;background:#0e0f12;color:#c8ff3e;
        display:flex;align-items:center;justify-content:space-between;padding:0 20px;
        font-family:"Consolas",monospace;font-size:18px;font-weight:700;
      }
      .dots{display:flex;gap:9px}
      .dots b{width:13px;height:13px;border-radius:50%;display:block}
      .frame img{display:block;width:100%;height:auto}
      .chat{display:flex;flex-direction:column;gap:14px}
      .bubble{
        padding:16px 24px;border-radius:20px;border:3.5px solid #0e0f12;
        box-shadow:5px 5px 0 #0e0f12;font-size:28px;font-weight:700;line-height:1.28;
        display:flex;align-items:center;gap:14px;
      }
      .bubble.you{background:#2b2eff;color:#fff;align-self:flex-end;max-width:92%}
      .bubble.ai{background:#c8ff3e;color:#0e0f12;align-self:flex-start;max-width:94%}
      .bubble.sys{background:#0e0f12;color:#ffd83d;align-self:center;font-family:"Consolas",monospace;font-size:24px}
      .brole{font-family:"Consolas",monospace;font-size:18px;padding:4px 10px;border-radius:8px;background:rgba(0,0,0,0.2);letter-spacing:0.06em;flex-shrink:0}
      .bubble.ai .brole{background:#0e0f12;color:#c8ff3e}
      .eq{display:inline-flex;gap:4px;align-items:center;height:22px}
      .eq i{display:block;width:5px;border-radius:3px;background:#c8ff3e}
      .eq i:nth-child(1){height:10px}.eq i:nth-child(2){height:22px}.eq i:nth-child(3){height:14px}.eq i:nth-child(4){height:20px}
      .cap-wrap{
        background:#0e0f12;color:#fbfbf8;border-radius:24px;
        border:4px solid #0e0f12;box-shadow:8px 8px 0 #c8ff3e;
        padding:26px 32px;font-size:32px;font-weight:700;line-height:1.3;
      }
      .step{font-family:"Consolas",monospace;font-size:19px;color:#c8ff3e;margin-bottom:8px;letter-spacing:0.06em}
    </style></head><body>
      <div class="prog"></div>
      <div class="top">
        <div class="meta">
          <div class="brand"><div class="logo">|||</div>Standly</div>
          <div class="tag">${escHtml(clip.tag)}</div>
        </div>
        <div>
          <div class="h1">${escHtml(clip.headline)}</div>
          <div class="accent">${escHtml(clip.accent)}</div>
        </div>
      </div>
      <div class="stage">
        <div class="frame">
          <div class="chrome">
            <span class="dots"><b style="background:#ff5545"></b><b style="background:#ffd83d"></b><b style="background:#24d18e"></b></span>
            <span>standly.local · real UI</span>
          </div>
          <img src="${shotUri}"/>
        </div>
        ${chatHtml ? `<div class="chat">${chatHtml}</div>` : ""}
      </div>
      <div class="cap-wrap">
        <div class="step">${String(idx + 1).padStart(2, "0")} / ${total} · LIVE CAPTURE</div>
        ${escHtml(clip.caption)}
      </div>
    </body></html>`;
  }

  // 1920 x 1080 landscape editorial layout (YouTube / LinkedIn / README)
  return `<!doctype html><html><head><meta charset="utf-8"><style>
    *{box-sizing:border-box;margin:0;padding:0}
    body{
      width:1920px;height:1080px;overflow:hidden;
      background:#fbfbf8;color:#0e0f12;
      font-family:"Segoe UI",system-ui,sans-serif;
      background-image:radial-gradient(rgba(14,15,18,0.085) 1.5px,transparent 1.5px);
      background-size:24px 24px;
      display:grid;grid-template-columns:540px 1fr;gap:40px;
      padding:44px 48px;align-items:center;
    }
    .prog{position:fixed;top:0;left:0;height:10px;width:${pct}%;background:#2b2eff;}
    .left{display:flex;flex-direction:column;justify-content:space-between;height:984px;padding:12px 0}
    .meta{display:flex;flex-direction:column;align-items:flex-start;gap:18px}
    .brand{display:inline-flex;align-items:center;gap:12px;font-weight:900;font-size:32px;letter-spacing:-0.03em}
    .logo{width:46px;height:46px;border-radius:12px;background:#c8ff3e;border:3px solid #0e0f12;box-shadow:3px 3px 0 #0e0f12;display:grid;place-items:center;font-size:21px;font-weight:900}
    .tag{
      background:${clip.tagBg};color:${clip.tagFg};
      border:3px solid #0e0f12;box-shadow:4px 4px 0 #0e0f12;
      border-radius:999px;padding:9px 20px;font-family:"Consolas",monospace;
      font-weight:700;font-size:19px;letter-spacing:0.06em;
    }
    .h1{font-size:70px;font-weight:900;line-height:0.97;letter-spacing:-0.04em}
    .accent{
      display:inline-block;margin-top:14px;padding:10px 22px;border-radius:14px;
      background:${clip.accentBg};color:${accentFg};
      border:4px solid #0e0f12;box-shadow:6px 6px 0 #0e0f12;
      font-size:40px;font-weight:900;letter-spacing:-0.03em;line-height:1.08;
    }
    .chat{display:flex;flex-direction:column;gap:12px;margin:18px 0}
    .bubble{
      padding:14px 20px;border-radius:18px;border:3px solid #0e0f12;
      box-shadow:5px 5px 0 #0e0f12;font-size:21px;font-weight:700;line-height:1.28;
      display:flex;align-items:flex-start;gap:10px;
    }
    .bubble.you{background:#2b2eff;color:#fff}
    .bubble.ai{background:#c8ff3e;color:#0e0f12}
    .bubble.sys{background:#0e0f12;color:#ffd83d;font-family:"Consolas",monospace;font-size:18px;align-items:center}
    .brole{font-family:"Consolas",monospace;font-size:14px;padding:3px 8px;border-radius:6px;background:rgba(0,0,0,0.22);letter-spacing:0.06em;flex-shrink:0;margin-top:2px}
    .bubble.ai .brole{background:#0e0f12;color:#c8ff3e}
    .eq{display:inline-flex;gap:3px;align-items:center;height:18px;flex-shrink:0}
    .eq i{display:block;width:4px;border-radius:2px;background:#c8ff3e}
    .eq i:nth-child(1){height:8px}.eq i:nth-child(2){height:18px}.eq i:nth-child(3){height:12px}.eq i:nth-child(4){height:16px}
    .cap-wrap{
      background:#0e0f12;color:#fbfbf8;border-radius:22px;
      border:4px solid #0e0f12;box-shadow:7px 7px 0 #c8ff3e;
      padding:22px 26px;font-size:24px;font-weight:700;line-height:1.35;
    }
    .step{font-family:"Consolas",monospace;font-size:16px;color:#c8ff3e;margin-bottom:8px;letter-spacing:0.06em}
    .right{display:flex;align-items:center;justify-content:center}
    .frame{
      width:100%;max-width:1216px;border-radius:24px;overflow:hidden;
      border:4px solid #0e0f12;box-shadow:10px 10px 0 #0e0f12;background:#fff;
    }
    .chrome{
      height:40px;background:#0e0f12;color:#c8ff3e;
      display:flex;align-items:center;justify-content:space-between;padding:0 18px;
      font-family:"Consolas",monospace;font-size:16px;font-weight:700;
    }
    .dots{display:flex;gap:8px}
    .dots b{width:12px;height:12px;border-radius:50%;display:block}
    .frame img{display:block;width:100%;height:auto}
  </style></head><body>
    <div class="prog"></div>
    <div class="left">
      <div class="meta">
        <div class="brand"><div class="logo">|||</div>Standly</div>
        <div class="tag">${escHtml(clip.tag)}</div>
        <div>
          <div class="h1">${escHtml(clip.headline)}</div>
          <div class="accent">${escHtml(clip.accent)}</div>
        </div>
      </div>
      ${chatHtml ? `<div class="chat">${chatHtml}</div>` : "<div></div>"}
      <div class="cap-wrap">
        <div class="step">${String(idx + 1).padStart(2, "0")} / ${total} · REAL APP CAPTURE</div>
        ${escHtml(clip.caption)}
      </div>
    </div>
    <div class="right">
      <div class="frame">
        <div class="chrome">
          <span class="dots"><b style="background:#ff5545"></b><b style="background:#ffd83d"></b><b style="background:#24d18e"></b></span>
          <span>standly.local · real FastAPI + Next.js capture</span>
        </div>
        <img src="${shotUri}"/>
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

async function waitForUrl(url, timeoutMs = 20000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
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

function runFfmpeg(args, label) {
  return new Promise((res, rej) => {
    const p = spawn("ffmpeg", ["-y", "-hide_banner", "-loglevel", "error", ...args], { stdio: ["ignore", "pipe", "pipe"] });
    let err = "";
    p.stderr.on("data", (d) => (err += d.toString()));
    p.on("close", (rc) => {
      if (rc === 0) res();
      else rej(new Error(`ffmpeg (${label}) failed (${rc}): ${err}`));
    });
  });
}

async function renderFormat(cdp, name, width, height, outFile, posterFile) {
  console.log(`\n=== Rendering ${name} (${width}x${height}) ===`);
  const framesDir = path.join(__dirname, `frames_${name}`);
  const segsDir = path.join(__dirname, `segs_${name}`);
  fs.mkdirSync(framesDir, { recursive: true });
  fs.mkdirSync(segsDir, { recursive: true });

  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width,
    height,
    deviceScaleFactor: 1,
    mobile: false,
  });

  const segPaths = [];
  for (let i = 0; i < CLIPS.length; i++) {
    const clip = CLIPS[i];
    const html = buildHtml(clip, i, CLIPS.length, width, height);
    const htmlPath = path.join(framesDir, `${clip.id}.html`);
    const pngPath = path.join(framesDir, `${clip.id}.png`);
    const segPath = path.join(segsDir, `${String(i).padStart(2, "0")}_${clip.id}.mp4`);
    fs.writeFileSync(htmlPath, html, "utf-8");

    await cdp.send("Page.navigate", { url: "file:///" + htmlPath.replace(/\\/g, "/") });
    await sleep(140);
    await cdp.send("Runtime.evaluate", { expression: "document.readyState", returnByValue: true });
    const { data } = await cdp.send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(pngPath, Buffer.from(data, "base64"));

    // Save strongest settled hook frame as poster
    if (i === 0) {
      await runFfmpeg(["-i", pngPath, "-q:v", "2", posterFile], `poster_${name}`);
    }

    // Smooth 30fps beat-synced zoompan (no audio per segment)
    const frames = Math.round(clip.dur * FPS);
    const dz = (clip.z1 - clip.z0) / Math.max(1, frames - 1);
    const zExpr = `${clip.z0.toFixed(4)}+(${dz.toFixed(6)})*on`;
    const fx = clip.focus ? clip.focus[0] : 0.5;
    const fy = clip.focus ? clip.focus[1] : 0.5;
    const xExpr = `max(0,min(iw-iw/zoom,(iw*${fx.toFixed(3)})-(iw/zoom/2)))`;
    const yExpr = `max(0,min(ih-ih/zoom,(ih*${fy.toFixed(3)})-(ih/zoom/2)))`;
    // Short punchy micro fade-in (0.08s) only inside clip to keep cuts razor-sharp without mud
    const vf = `scale=${width}:${height},zoompan=z='${zExpr}':x='${xExpr}':y='${yExpr}':d=${frames}:s=${width}x${height}:fps=${FPS},fade=t=in:st=0:d=0.08,format=yuv420p`;
    await runFfmpeg(
      [
        "-loop", "1", "-i", pngPath,
        "-vf", vf,
        "-t", String(clip.dur),
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-r", String(FPS),
        segPath,
      ],
      `seg_${clip.id}`
    );
    segPaths.push(segPath);
    console.log(`  [${name}] ${String(i + 1).padStart(2, "0")}/${CLIPS.length} ${clip.id} (${clip.dur}s)`);
  }

  // Concat all segments + mux procedural 120 BPM soundtrack.wav
  const listFile = path.join(segsDir, "concat.txt");
  fs.writeFileSync(listFile, segPaths.map((p) => `file '${p.replace(/\\/g, "/")}'`).join("\n"), "utf-8");

  await runFfmpeg(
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
  const userDataDir = path.join(__dirname, "chrome_render_profile");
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
      "about:blank",
    ],
    { stdio: "ignore" }
  );

  try {
    const res = await waitForUrl(`http://127.0.0.1:${CDP_PORT}/json/list`);
    const targets = await res.json();
    const pageTarget = targets.find((t) => t.type === "page") || targets[0];
    const cdp = new CDP(pageTarget.webSocketDebuggerUrl);
    await cdp.ready;
    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");

    await renderFormat(
      cdp,
      "landscape",
      1920,
      1080,
      path.join(OUT_DIR, "standly-landscape-1920x1080.mp4"),
      path.join(OUT_DIR, "standly-landscape-poster.jpg")
    );
    if (!process.argv.includes("--landscape-only")) {
      await renderFormat(
        cdp,
        "vertical",
        1080,
        1920,
        path.join(OUT_DIR, "standly-vertical-1080x1920.mp4"),
        path.join(OUT_DIR, "standly-vertical-poster.jpg")
      );
    }

    cdp.close();
  } finally {
    try {
      chromeProc.kill("SIGTERM");
    } catch {
      // ignore
    }
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
