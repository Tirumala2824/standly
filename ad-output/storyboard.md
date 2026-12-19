# Standly — High-Energy Marketing Ad Storyboard (64s · 120 BPM)

- **Format:** `1080×1920` vertical (Reels / Shorts / TikTok) + `1920×1080` landscape (YouTube / LinkedIn)
- **Style:** Gen Z social ad — alternating obsidian / lime / cobalt / off-white visual punches, fast beat-synced cuts, crisp iPhone-style frame for real mobile web captures (`390×844`), zero cringe, 100% real features
- **Data:** `seeds/seed.original.json` (8 engineers, 17 updates, `2026-12-14`–`2026-12-16`) + 1 simulated HMAC-signed webhook call (`Karan Joshi`, `call #18`, offline `dry_run`)
- **Audio:** Original 64.0s 120 BPM synthesized upbeat commercial track + beat-locked UI SFX (zero licensed music, zero external downloads)

| Scene | Time (Dur) | Visuals | On-Screen Text | Captions | Music Cue |
|---|---|---|---|---|---|
| **1. Hook** | `0:00–0:04` (4s) | High-contrast `#0E0F12` flash → real **Rahul ↔ Priya** conflict card snap-zoom | `STOP DOING` / `10AM STANDUPS.` | Two devs waited on each other for 2 days. Caught automatically. | Tension riser → heavy bass drop at `0:04` |
| **2. AI Agent Calling** *(simulated)* | `0:04–0:18` (14s) | Real `/team` **Call** (`dry run`) → `/calls/18` (`Karan Joshi`) with 3-turn animated **`agent:` / `user:`** call captions → `Extracted update` split panel (`SIMULATED CALL`) | `AGENT CALLS.` / `YOU DON'T.` | Agent asks yesterday, today, blockers → Karan reports Redis creds blocker → rules extract structured update. | Four-on-floor kicks in + UI pop on every turn |
| **3. Real-Time on Mobile Web** *(honest adaptation)* | `0:18–0:36` (18s) | Clean **phone frame** (`390×844` real mobile web UI): Brief → `MIC LIVE` → types `"What is blocking Rahul and Priya?"` → `SCANNING…` → live cited reply → follow-up `"What about Arjun?"` → live reply → mobile call transcript-to-signal view | `VOICE → RECEIPTS` / `LIVE ON MOBILE WEB` | Standly isn't a unit converter — it turns raw standup talk into cited team briefs live on mobile web. | Bright synth arp + sidechain groove peaks |
| **4. Result / Proof** *(labeled sample)* | `0:36–0:48` (12s) | Rapid alternating beats (`SAMPLE DATA` pill): `2-DAY LOOP` (`#13 ↔ #14`) → `3-DAY BLOCKER` (`Arjun Rao`) → `BEFORE: UNVERIFIED` → click **Verify** → `AFTER: VERIFIED ✓` | `NO VIBES.` / `JUST PROOF.` | Sample data: 3 blockers across 5 of 12 updates. Standly never auto-verifies — humans click Verify. | Sparkle chime on Verify click |
| **5. RBAC Flex** | `0:48–0:57` (9s) | Fast beat-cuts: **C-Level `15/15`** → **Access matrix** → **Team `1/15` only** (`14 hidden`) | `SAME APP.` / `DIFF CLEARANCE.` | C-Level sees every role. Contributors see only their own lane. | Snappy clap-stutter fill into drop |
| **6. Call to Action** | `0:57–1:04` (7s) | Bold `#C8FF3E` / `#0E0F12` hero lockup with desktop + phone preview | `STANDLY` / `PROGRESS. NO MEETING.` | Try the offline demo in 30s — `demo/run_demo.py` | Big final chord hit + clean tail |

## Scenes / Features Not Shown & Why
- **Currency / unit / language converter & native mobile app:** Do not exist — Standly is a responsive Next.js web app that converts standup transcripts & voice/text questions into cited team intelligence.
- **`Sync calls from Bolna` button (`SyncCallsButton.tsx`):** Posts to `POST /api/calls/sync`, which does not exist in `backend/app/routes/calls.py` (returns `404`). Excluded from the ad.
- **Live Bolna telephony audio & LLM extraction:** Disabled (`dry_run` + deterministic rules) so zero API keys or real phone numbers are used.
- **Voiceover / TTS call audio:** Windows `System.Speech` TTS errored in the sandbox; animated captions + synthesized upbeat music carry the ad cleanly.
