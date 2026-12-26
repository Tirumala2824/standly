import type {
  AgentReply,
  CitedSource,
  Commitment,
  DailyReport,
  Employee,
  Insight,
  UpdateRow,
} from "./types";

const KIND_RANK: Record<Insight["kind"], number> = {
  circular_dependency: 0,
  delayed_commitment: 1,
  recurring_blocker: 2,
  one_way_dependency: 4,
  ambiguous_dependency: 3,
};

const SEV_RANK: Record<Insight["severity"], number> = {
  high: 0,
  medium: 1,
  low: 2,
};

// Soft tints so faces read as people, not as status colours.
const AVATAR_TONES = ["#e3ecce", "#efe5c8", "#d3e8dc", "#f0d9d4", "#dcdcf0", "#d2e6ee"] as const;

export function formatEnum(value: string): string {
  return value.replace(/_/g, " ");
}

/** Sentence-case label for display, e.g. "delayed_commitment" -> "Delayed commitment". */
export function formatLabel(value: string): string {
  const text = formatEnum(value).trim();
  return text ? text[0].toUpperCase() + text.slice(1) : text;
}

/** Headlines and titles end without a period; quotes keep theirs. */
export function cleanTitle(value: string): string {
  return value.trim().replace(/[.\s]+$/, "");
}

export function capitalize(value: string): string {
  return value ? value[0].toUpperCase() + value.slice(1) : value;
}

export function formatShortDate(iso: string | null | undefined): string {
  if (!iso) return "";
  const parts = iso.split("-");
  if (parts.length !== 3) return iso;
  const d = new Date(Date.UTC(Number(parts[0]), Number(parts[1]) - 1, Number(parts[2])));
  return d.toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
}

/** Rewrites ISO dates inside backend sentences ("by 2026-12-18") to the display format. */
export function humanizeDates(text: string): string {
  return text.replace(/\b(\d{4}-\d{2}-\d{2})\b/g, (iso) => formatShortDate(iso));
}

/** "19 Dec" for compact date tabs. */
export function formatDayMonth(iso: string | null | undefined): string {
  if (!iso) return "";
  const parts = iso.split("-");
  if (parts.length !== 3) return iso;
  const d = new Date(Date.UTC(Number(parts[0]), Number(parts[1]) - 1, Number(parts[2])));
  return d.toLocaleDateString("en-GB", { day: "numeric", month: "short", timeZone: "UTC" });
}

/** "2026-12-19 07:58:50" -> "19 Dec 2026 07:58", same clock as stored, no timezone shift. */
export function formatStamp(value: string | null | undefined): string {
  if (!value) return "";
  const m = /^(\d{4}-\d{2}-\d{2})[T ](\d{2}:\d{2})/.exec(value);
  if (!m) return value;
  return `${formatShortDate(m[1])} ${m[2]}`;
}

export function parseTeam(role: string | null | undefined): string {
  if (!role) return "";
  const segs = role.split("·").map((s) => s.trim());
  return segs.length > 1 ? segs[segs.length - 1] : "";
}

export function initialsOf(name: string): string {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((p) => p[0].toUpperCase())
    .join("");
}

export function avatarTone(name: string): string {
  let h = 0;
  for (let i = 0; i < name.length; i++) {
    h = (h * 31 + name.charCodeAt(i)) % AVATAR_TONES.length;
  }
  return AVATAR_TONES[Math.abs(h)];
}

export function buildEmployeeMeta(employees: Employee[]) {
  const map: Record<string, { id: number; team: string; role: string; initials: string; tone: string }> = {};
  for (const e of employees) {
    map[e.name] = {
      id: e.id,
      team: parseTeam(e.role),
      role: e.role ?? "",
      initials: initialsOf(e.name),
      tone: avatarTone(e.name),
    };
  }
  return map;
}

export function extractTeams(employees: Employee[]): { name: string; count: number }[] {
  const counts = new Map<string, number>();
  for (const e of employees) {
    const team = parseTeam(e.role);
    if (!team) continue;
    counts.set(team, (counts.get(team) ?? 0) + 1);
  }
  return Array.from(counts.entries())
    .map(([name, count]) => ({ name, count }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
}

export function sortInsights(insights: Insight[]): Insight[] {
  return [...insights].sort((a, b) => {
    const kr = KIND_RANK[a.kind] - KIND_RANK[b.kind];
    if (kr !== 0) return kr;
    const sr = SEV_RANK[a.severity] - SEV_RANK[b.severity];
    if (sr !== 0) return sr;
    return a.title.localeCompare(b.title);
  });
}

export function uniqueInsights(insights: Insight[]): Insight[] {
  const seen = new Set<string>();
  const out: Insight[] = [];
  for (const item of sortInsights(insights)) {
    if (seen.has(item.id)) continue;
    seen.add(item.id);
    out.push(item);
  }
  return out;
}

/** Extracts top repeated meaningful words from live blockers to drive dynamic prompt chips & placeholders. */
export function extractTopBlockerTerms(dayUpdates: UpdateRow[], limit = 3): string[] {
  const stop = new Set([
    "the", "and", "for", "with", "from", "waiting", "pending", "unable", "still",
    "not", "available", "data", "unstable", "response", "access", "approval", "insufficient",
  ]);
  const counts = new Map<string, number>();
  for (const u of dayUpdates) {
    for (const b of u.blockers) {
      const words = b.toLowerCase().replace(/[^a-z0-9\s-]/g, " ").split(/\s+/);
      for (const w of words) {
        if (w.length < 3 || stop.has(w)) continue;
        counts.set(w, (counts.get(w) ?? 0) + 1);
      }
    }
  }
  return Array.from(counts.entries())
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .slice(0, limit)
    .map(([w]) => w);
}

/** Builds clickable query chips strictly from live API records — zero static text. */
export function buildSuggestedPrompts(
  report: DailyReport,
  dayUpdates: UpdateRow[],
  commitments: Commitment[]
): string[] {
  const prompts: string[] = [];
  const terms = extractTopBlockerTerms(dayUpdates, 2);
  if (terms[0]) {
    prompts.push(`what's blocking ${terms[0]}?`);
  }
  const topInsight = uniqueInsights(report.insights)[0];
  const leadPerson = topInsight?.employees[0] ?? dayUpdates.find((u) => u.blockers.length > 0)?.employee_name;
  if (leadPerson) {
    const firstName = leadPerson.split(/\s+/)[0];
    prompts.push(`show me what ${firstName} said`);
  }
  if (terms[1]) {
    prompts.push(`${terms[1]} blockers`);
  }
  if (commitments.some((c) => c.effective_status === "delayed" || c.effective_status === "open")) {
    prompts.push(`open commitments`);
  }
  return Array.from(new Set(prompts)).slice(0, 4);
}

/**
 * Headline for the brief: the highlighted figure plus the date, and one line of facts under it.
 * `full` is the spoken version, a plain sentence built from the same numbers.
 */
export function buildOpeningParts(report: DailyReport, dayUpdates: UpdateRow[]): {
  prefix: string;
  highlight: string;
  suffix: string;
  facts: string;
  full: string;
} {
  const { blockers_reported_today, employees_registered } = report.summary;
  const deduped = uniqueInsights(report.insights);
  const highCount = deduped.filter((i) => i.severity === "high").length;
  const dateLabel = formatShortDate(report.date);
  const reported = new Set(dayUpdates.map((u) => u.employee_name)).size;
  const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

  const facts = `${reported} of ${employees_registered} people reported · ${plural(blockers_reported_today, "blocker")}`;
  const spokenFacts = `${reported} of ${employees_registered} people reported, with ${plural(blockers_reported_today, "blocker")}.`;

  let highlight: string;
  let suffix: string;
  if (deduped.length === 0) {
    highlight = "No open items";
    suffix = ` on ${dateLabel}`;
  } else if (highCount > 0) {
    highlight = `${highCount} high-priority`;
    suffix = ` item${highCount === 1 ? "" : "s"} on ${dateLabel}`;
  } else {
    highlight = plural(deduped.length, "item");
    suffix = ` to check on ${dateLabel}`;
  }

  return { prefix: "", highlight, suffix, facts, full: `${highlight}${suffix}. ${spokenFacts}` };
}

export function summarizeForSpeech(insight: Insight): string {
  const firstQuote = insight.evidence[0]?.quote;
  const sentence = (text: string) => `${cleanTitle(text)}.`;
  return firstQuote
    ? `${sentence(insight.title)} ${sentence(firstQuote)}`
    : `${sentence(insight.title)} ${insight.recommended_action}`;
}

function toSource(u: UpdateRow, quote: string): CitedSource {
  return {
    update_id: u.id,
    call_id: u.call_id ?? null,
    employee: u.employee_name,
    date: u.update_date,
    quote,
  };
}

export function answerQuestion(
  rawQuery: string,
  report: DailyReport,
  allUpdates: UpdateRow[],
  dayUpdates: UpdateRow[],
  commitments: Commitment[]
): AgentReply {
  const q = rawQuery.trim();
  const ql = q.toLowerCase();
  const tokens = ql
    .replace(/[^a-z0-9\s-]/g, " ")
    .split(/\s+/)
    .filter(
      (t) =>
        t.length >= 3 &&
        ![
          "the", "what", "whats", "show", "tell", "about", "with", "from",
          "said", "for", "and", "are", "who", "has", "have", "any",
          "work", "status", "today", "still", "been",
        ].includes(t)
    );

  // 1. Direct employee name lookup
  const matchedEmployees = Array.from(
    new Set(
      allUpdates
        .filter((u) => {
          const parts = u.employee_name.toLowerCase().split(/\s+/);
          return parts.some((p) => p.length >= 3 && ql.includes(p));
        })
        .map((u) => u.employee_name)
    )
  );

  if (
    matchedEmployees.length > 0 &&
    (ql.includes("said") || ql.includes("update") || ql.includes("show") || ql.includes("what"))
  ) {
    const empSet = new Set(matchedEmployees);
    const relevant = allUpdates.filter((u) => empSet.has(u.employee_name)).slice(0, 6);
    const latest = relevant[0];
    const items = relevant.map(
      (u) =>
        `${u.employee_name} (${formatShortDate(u.update_date)}): ${u.yesterday_update ?? u.today_plan ?? ""}${
          u.blockers.length ? ` · ${u.blockers.join("; ")}` : ""
        }`
    );
    const sources: CitedSource[] = relevant.map((u) =>
      toSource(u, u.blockers[0] ?? u.yesterday_update ?? u.today_plan ?? "")
    );
    const matchedInsight = uniqueInsights(report.insights).find((i) => i.employees.some((e) => empSet.has(e)));
    const spoken =
      items.length <= 2
        ? items.join(" ")
        : `${matchedEmployees.join(" and ")} have ${relevant.length} updates. Latest from ${latest.employee_name} on ${formatShortDate(latest.update_date)} is on screen.`;
    return {
      question: q,
      lead: `${matchedEmployees.join(" & ")} · ${relevant.length} update${relevant.length === 1 ? "" : "s"}`,
      spoken,
      items,
      sources,
      matchedInsightId: matchedInsight?.id,
    };
  }

  // 2. Blocker / dependency / topic query
  if (ql.includes("block") || ql.includes("stuck") || ql.includes("wait") || ql.includes("depend")) {
    const topicTokens = tokens.filter(
      (t) =>
        !["blocking", "blocked", "blocker", "blockers", "stuck", "waiting", "dependency", "dependencies"].includes(t)
    );
    const sorted = uniqueInsights(report.insights);
    let matches = sorted.filter((i) => {
      if (topicTokens.length === 0) return true;
      const hay = `${i.title} ${i.body} ${i.employees.join(" ")} ${i.evidence.map((e) => e.quote).join(" ")}`.toLowerCase();
      return topicTokens.some((t) => hay.includes(t));
    });
    if (matches.length === 0) matches = sorted.slice(0, 4);

    const sources: CitedSource[] = [];
    const seen = new Set<string>();
    for (const m of matches) {
      for (const e of m.evidence) {
        const key = `${e.update_id}:${e.quote}`;
        if (!seen.has(key) && sources.length < 8) {
          seen.add(key);
          const u = allUpdates.find((row) => row.id === e.update_id);
          sources.push({
            update_id: e.update_id,
            call_id: u?.call_id ?? null,
            employee: e.employee,
            date: e.update_date,
            quote: e.quote,
          });
        }
      }
    }

    const items = matches.slice(0, 6).map((m) => `${m.title} — ${m.evidence[0]?.quote ?? m.body}`);
    const spoken =
      matches.length <= 2
        ? matches.map((m) => `${m.title}: ${m.evidence[0]?.quote ?? ""}`).join(" ")
        : `${matches.length} items match. Top ${items.length} listed below with source quotes.`;

    return {
      question: q,
      lead: `${matches.length} matching item${matches.length === 1 ? "" : "s"}`,
      spoken,
      items,
      sources,
      matchedInsightId: matches[0]?.id,
    };
  }

  // 3. Commitments
  if (ql.includes("commit") || ql.includes("delay") || ql.includes("slip") || ql.includes("due") || ql.includes("open")) {
    const delayed = commitments.filter((c) => c.effective_status === "delayed");
    const open = commitments.filter((c) => c.effective_status !== "reported_done");
    const list = delayed.length > 0 ? delayed : open;
    const items = list
      .slice(0, 6)
      .map(
        (c) =>
          `${c.employee_name}: ${c.description} (${formatEnum(c.effective_status)}${
            c.expected_date ? `, ${formatShortDate(c.expected_date)}` : ""
          })`
      );
    const sources: CitedSource[] = list
      .slice(0, 6)
      .filter((c) => c.source_update_id !== null)
      .map((c) => {
        const u = allUpdates.find((row) => row.id === c.source_update_id);
        return {
          update_id: c.source_update_id as number,
          call_id: u?.call_id ?? null,
          employee: c.employee_name,
          date: u?.update_date ?? c.expected_date,
          quote: c.blocker ?? c.description,
        };
      });
    const spoken =
      delayed.length > 0
        ? `${delayed.length} delayed. ${delayed.length <= 2 ? items.join(" ") : "Listed on screen with source updates."}`
        : `${open.length} open on ${formatShortDate(report.date)}. Listed below with quotes.`;
    return {
      question: q,
      lead:
        delayed.length > 0
          ? `${delayed.length} delayed commitment${delayed.length === 1 ? "" : "s"}`
          : `${open.length} open commitment${open.length === 1 ? "" : "s"}`,
      spoken,
      items,
      sources,
    };
  }

  // 4. General keyword search across today's updates
  const scored = dayUpdates
    .map((u) => {
      const hay = `${u.employee_name} ${u.yesterday_update ?? ""} ${u.today_plan ?? ""} ${u.blockers.join(" ")} ${u.dependencies.join(" ")}`.toLowerCase();
      const hits = tokens.filter((t) => hay.includes(t)).length;
      return { u, hits };
    })
    .filter((x) => x.hits > 0)
    .sort((a, b) => b.hits - a.hits);

  if (scored.length > 0) {
    const picked = scored.slice(0, 6).map((x) => x.u);
    const items = picked.map((u) => `${u.employee_name}: ${u.blockers[0] ?? u.yesterday_update ?? u.today_plan ?? ""}`);
    const sources = picked.map((u) => toSource(u, u.blockers[0] ?? u.yesterday_update ?? u.today_plan ?? ""));
    const spoken =
      picked.length <= 2
        ? items.join(" ")
        : `${picked.length} updates on ${formatShortDate(report.date)} match "${q}". Listed on screen.`;
    return {
      question: q,
      lead: `${picked.length} matching update${picked.length === 1 ? "" : "s"}`,
      spoken,
      items,
      sources,
    };
  }

  const top = uniqueInsights(report.insights).slice(0, 4);
  const sources: CitedSource[] = top.flatMap((t) =>
    t.evidence.slice(0, 1).map((e) => {
      const u = allUpdates.find((row) => row.id === e.update_id);
      return {
        update_id: e.update_id,
        call_id: u?.call_id ?? null,
        employee: e.employee,
        date: e.update_date,
        quote: e.quote,
      };
    })
  );
  return {
    question: q,
    lead: `Top ${top.length} open items on ${formatShortDate(report.date)}`,
    spoken:
      top.length > 0
        ? `No exact match for "${q}". Showing the top ${top.length} open items on screen.`
        : `No matching updates on ${formatShortDate(report.date)}.`,
    items: top.map((t) => `${t.title} — ${t.evidence[0]?.quote ?? t.body}`),
    sources,
    matchedInsightId: top[0]?.id,
  };
}
