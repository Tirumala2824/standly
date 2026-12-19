# Standly — Demo Video Storyboard (72s · 120 BPM)

- **Formats:** `1080×1920` vertical (Reels / Shorts / TikTok) + `1920×1080` landscape (YouTube / LinkedIn / README)
- **Visual Identity:** Exact Standly palette (`#FBFBF8` off-white, `#0E0F12` obsidian, `#2B2EFF` cobalt, `#C8FF3E` acid lime, `#FF5545` coral, `#24D18E` mint, `#FFD83D` sun) + Syne / Plus Jakarta Sans / Space Mono typography
- **Audio:** Original procedural 120 BPM upbeat instrumental soundtrack + UI SFX synthesized locally (no licensed audio, no voiceover)
- **Data:** Repo sample data `seeds/seed.original.json` (8 engineers, 17 updates, `2026-12-14`–`2026-12-16`) + 1 simulated HMAC-signed webhook call (offline `dry_run`, zero real phone calls)

| # | Time | Dur | Screen / Source | Action & Visual Treatment | On-Screen Text | Caption |
|---|---|---|---|---|---|---|
| 1 | `0:00–0:04` | 4s | `/items/[circular-id]` | **HOOK:** Snap straight into the **Rahul Mehta ↔ Priya Nair** circular dependency card, punchy zoom on both cited quotes | `NO 10AM STANDUP` / `STILL CAUGHT THIS.` | Two devs quietly waiting on each other for 2 days. Standly caught it in receipts. |
| 2 | `0:04–0:10` | 6s | `/login` | Role card sweep + highlight pulse on **Engineering Manager** click | `PICK YOUR LANE` | Real HMAC session auth + role-based views backed by SQLite. |
| 3 | `0:10–0:18` | 8s | `/?date=2026-12-14..16` | Fast beat-cuts stepping `Dec 14 → Dec 15 → Dec 16`, highlighting sticker tags (`bolna · dry run`, `8/8`) | `ONE BRIEF. ZERO MEETING.` | Every day's updates, blockers, and visibility rules in one view. |
| 4 | `0:18–0:32` | 14s | `/` (`AgentStage` realtime conversation) | **LIVE CONVERSATION:** `listening` → typing `"What is blocking Rahul and Priya?"` → `thinking` (`Cross-checking 18 updates`) → real live reply (`Priya Nair & Rahul Mehta · 6 updates`) → follow-up `"What about Arjun?"` (`Arjun Rao · 3 updates`) | `LIVE CHAT · ASK THE RECEIPTS` | Back-and-forth Q&A straight from SQLite — every reply cites exact updates. |
| 5 | `0:32–0:44` | 12s | `/items/[circular-id]` | Zoom on **both quotes** (`#13` Rahul, `#14` Priya) → pan to related commitments → real click on **Verify** (`Rahul Mehta`: `in progress` → `verified` mint badge; `Priya Nair` stays pending) | `NO VIBES. JUST PROOF.` | Standly never auto-verifies a dev's word. A human Tech Lead checks first. |
| 6 | `0:44–0:55` | 11s | `/team` + `/calls/[demo-id]` | `/team` roster (`12/15 users visible`, `consent` + IST windows) → beat-cut into `/calls/18` split **Transcript (`agent:` / `user:`) | Extracted update** showing rule extraction | `CALL → TRANSCRIPT → SIGNAL` | Bolna AI calls with consent & IST guards. Offline dry-run + signed webhooks included. |
| 7 | `0:55–1:04` | 9s | `/executive` → `/access` → `Team` `/` | C-Level **15/15 users · 6/6 roles visible** → **Access & roles** SQLite matrix → snap-cut to **Team** (`1/15 users only`, `14 hidden`) | `SAME APP. DIFFERENT CLEARANCE.` | C-Level sees the whole org. Contributors see only their own lane. |
| 8 | `1:04–1:12` | 8s | Outro lockup | Crisp `#0E0F12` + `#C8FF3E` neo-brutalist card with real brief preview strip | `STANDLY` / `PROGRESS. NO MEETING.` | FastAPI · SQLite · Next.js 14 · Bolna AI. Run it offline in 30 seconds. |

## Features Not Shown Live
- **Live Bolna phone audio / outbound telephony:** `BOLNA_API_KEY` is disabled (`dry_run` mode) so no real phone calls are placed and no secrets are used.
- **LLM extraction path:** Uses the deterministic rule-based extractor (`method: rules`) since no LLM API key is configured.
- **Real human/TTS voiceover:** Replaced by upbeat synthesized instrumental music + UI SFX + readable punchy captions.
