# Applying the profile update

`README.md` in this folder is a drop-in replacement for `Tirumala2824/Tirumala2824/README.md`. It keeps the
existing banner (`assets/banner.svg`), resume and LinkedIn links from the current profile, and adds Standly as
the featured project. It has **not** been pushed; delete this folder from the Standly repo once it is applied.

The links to the Standly video and architecture point at `main`, so merge the Standly PR first.

## Exact steps

```bash
gh repo clone Tirumala2824/Tirumala2824 /tmp/profile && cd /tmp/profile
git switch -c feature-standly
cp <path-to-standly>/docs/github-profile/README.md README.md
git diff                                  # review
git commit -am "docs(profile): feature Standly"
git push -u origin feature-standly && gh pr create --fill   # or merge directly if you prefer
```

## Profile bio (Settings → Profile, 160 characters max)

> AI Engineer building agentic AI, voice AI and intelligent products. Python, FastAPI, Next.js. Bengaluru.

Or with the CLI: `gh api -X PATCH user -f bio="AI Engineer building agentic AI, voice AI and intelligent products. Python, FastAPI, Next.js. Bengaluru."`

## Suggested pinned repositories (Profile → Customize your pins)

1. `standly`
2. `contract-risk-analyzer`
3. `Comparative-Evaluation-Of-CNN`
4. `revenue_dashboard`
5. `Tirumala2824`

Pinning has no public API; do it in the GitHub UI.

## Standly repository metadata

```bash
gh repo edit Tirumala2824/standly \
  --description "AI voice standup agent that tracks commitments, detects blockers and dependencies, and helps engineering teams coordinate." \
  --add-topic voice-ai --add-topic agentic-ai --add-topic fastapi --add-topic nextjs --add-topic bolna-ai \
  --add-topic scrum --add-topic developer-productivity --add-topic team-coordination --add-topic ai-agents
```

Leave the website field empty until a verified live demo exists.
