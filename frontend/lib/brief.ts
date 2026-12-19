import type { AgentReply, CitedSource, Commitment, DailyReport, Insight, UpdateRow } from "./types";

const KIND_RANK: Record<Insight["kind"], number> = {
  circular_dependency: 0,
  delayed_commitment: 1,
  recurring_blocker: 2,
  one_way_dependency: 3,
};

const SEV_RANK: Record<Insight["severity"], number> = {
  high: 0,
  medium: 1,
  low: 2,
};

export const KIND_LABEL: Record<Insight["kind"], string> = {
  circular_dependency: "Mutual wait",
  delayed_commitment: "Delayed commitment",
  recurring_blocker: "Recurring blocker",
  one_way_dependency: "Possible dependency",
};

export function sortInsights(insights: Insight[]): Insight[] {
  return [...insights].sort((a, b) => {
    const kr = KIND_RANK[a.kind] - KIND_RANK[b.kind];
    if (kr !== 0) return kr;
    const sr = SEV_RANK[a.severity] - SEV_RANK[b.severity];
    if (sr !== 0) return sr;
    return a.title.localeCompare(b.title);
  });
}

/**
 * Deduplicates insights that share the exact same id (backend hashes kind + update_ids,
 * so ambiguous first-name matches can collide) before selecting today's top brief items.
 */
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

export function pickBriefItems(insights: Insight[], limit = 4): Insight[] {
  return uniqueInsights(insights).slice(0, limit);
}

/**
 * Composes Standly's opening line for the home view.
 * Counts are woven into prose; strictly factual — never evaluates an engineer.
 */
export function buildOpeningLine(report: DailyReport, dayUpdates: UpdateRow[]): string {
  const { blockers_reported_today, employees_registered } = report.summary;
  const reported = dayUpdates.length;
  const deduped = uniqueInsights(report.insights);
  const highCount = deduped.filter((i) => i.severity === "high").length;
  const prettyDate = formatShortDate(report.date);

  if (deduped.length === 0) {
    return `${reported} of ${employees_registered} engineers reported on ${prettyDate}. No open blockers or dependencies need your attention.`;
  }

  if (highCount > 0) {
    return `${blockers_reported_today} blocker${blockers_reported_today === 1 ? "" : "s"} reported across ${reported} of ${employees_registered} updates on ${prettyDate}, with ${highCount} high-priority item${highCount === 1 ? "" : "s"} worth hearing first.`;
  }

  return `${reported} of ${employees_registered} updates are in for ${prettyDate}, raising ${deduped.length} item${deduped.length === 1 ? "" : "s"} to check against source updates.`;
}

export function formatShortDate(iso: string | null): string {
  if (!iso) return "—";
  const parts = iso.split("-");
  if (parts.length !== 3) return iso;
  const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  const m = Number(parts[1]) - 1;
  return `${Number(parts[2])} ${months[m] ?? parts[1]} ${parts[0]}`;
}

export function summarizeForSpeech(insight: Insight): string {
  const firstQuote = insight.evidence[0]?.quote;
  if (firstQuote) {
    return `${insight.title}. Reported as: ${firstQuote}.`;
  }
  return `${insight.title}. ${insight.recommended_action}`;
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

/**
 * Answers a Tech Lead question strictly from loaded updates, insights, and commitments.
 * Never evaluates engineer performance; always cites source updates on screen.
 */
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
    .filter((t) => t.length >= 3 && !["the", "what", "whats", "show", "tell", "about", "with", "from", "said", "for", "and", "are", "who", "has", "have", "any", "work", "status", "today", "still", "been"].includes(t));

  // 1. Direct name match in updates ("show me what Priya said")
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

  if (matchedEmployees.length > 0 && (ql.includes("said") || ql.includes("update") || ql.includes("show") || ql.includes("what"))) {
    const empSet = new Set(matchedEmployees);
    const relevant = allUpdates.filter((u) => empSet.has(u.employee_name)).slice(0, 6);
    const latest = relevant[0];
    const items = relevant.map(
      (u) =>
        `${u.employee_name} (${formatShortDate(u.update_date)}): ${u.yesterday_update ?? u.today_plan ?? "Update logged."}${u.blockers.length ? ` Blocker: ${u.blockers.join("; ")}.` : ""}`
    );
    const sources: CitedSource[] = relevant.map((u) =>
      toSource(u, u.blockers[0] ?? u.yesterday_update ?? u.today_plan ?? "No quote text recorded.")
    );
    const matchedInsight = report.insights.find((i) => i.employees.some((e) => empSet.has(e)));
    const spoken =
      items.length <= 2
        ? items.join(" ")
        : `${matchedEmployees.join(" and ")} have ${relevant.length} updates on file. The latest from ${latest.employee_name} on ${formatShortDate(latest.update_date)} is on screen with the full list.`;
    return {
      question: q,
      lead: `${matchedEmployees.join(" & ")} — ${relevant.length} source update${relevant.length === 1 ? "" : "s"} found`,
      spoken,
      items,
      sources,
      matchedInsightId: matchedInsight?.id,
    };
  }

  // 2. Blocker / topic search ("what's blocking the auth work?", "smtp", "credentials", "qa", "api")
  if (ql.includes("block") || ql.includes("stuck") || ql.includes("wait") || ql.includes("depend")) {
    const topicTokens = tokens.filter((t) => !["blocking", "blocked", "blocker", "blockers", "stuck", "waiting", "dependency", "dependencies"].includes(t));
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
        : `${matches.length} open items match that. I listed the top ${items.length} on screen with their source quotes.`;

    return {
      question: q,
      lead: `${matches.length} matching open item${matches.length === 1 ? "" : "s"}`,
      spoken,
      items,
      sources,
      matchedInsightId: matches[0]?.id,
    };
  }

  // 3. Delayed / commitments question
  if (ql.includes("commit") || ql.includes("delay") || ql.includes("slip") || ql.includes("due")) {
    const delayed = commitments.filter((c) => c.effective_status === "delayed");
    const open = commitments.filter((c) => c.effective_status !== "reported_done");
    const list = delayed.length > 0 ? delayed : open;
    const items = list
      .slice(0, 6)
      .map((c) => `${c.employee_name}: ${c.description} (${c.effective_status.replace("_", " ")}${c.expected_date ? `, due ${formatShortDate(c.expected_date)}` : ""})`);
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
        ? `${delayed.length} commitment${delayed.length === 1 ? " is" : "s are"} delayed. ${delayed.length <= 2 ? items.join(" ") : "I put the list on screen with source updates."}`
        : `No delayed commitments on ${report.date}. ${open.length} commitment${open.length === 1 ? " is" : "s are"} still open or in progress — listed on screen.`;

    return {
      question: q,
      lead: delayed.length > 0 ? `${delayed.length} delayed commitment${delayed.length === 1 ? "" : "s"}` : `${open.length} open commitment${open.length === 1 ? "" : "s"}`,
      spoken,
      items,
      sources,
    };
  }

  // 4. General keyword search across all updates on or before report date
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
    const items = picked.map((u) => `${u.employee_name}: ${u.blockers[0] ?? u.yesterday_update ?? u.today_plan ?? "Update recorded."}`);
    const sources = picked.map((u) => toSource(u, u.blockers[0] ?? u.yesterday_update ?? u.today_plan ?? "Update recorded."));
    const spoken =
      picked.length <= 2
        ? items.join(" ")
        : `${picked.length} updates from ${formatShortDate(report.date)} match "${q}". They are listed on screen with quotes.`;
    return {
      question: q,
      lead: `${picked.length} update${picked.length === 1 ? "" : "s"} matched on ${formatShortDate(report.date)}`,
      spoken,
      items,
      sources,
    };
  }

  // 5. Fallback summary of today's top items
  const top = pickBriefItems(report.insights, 4);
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
    lead: `No direct keyword match — showing top ${top.length} items for ${formatShortDate(report.date)}`,
    spoken:
      top.length > 0
        ? `I didn't find an exact match for that phrase. Here are the top ${top.length} open items on screen.`
        : `I didn't find matching updates on ${formatShortDate(report.date)}. Try asking about an engineer by name or about blockers.`,
    items: top.map((t) => `${t.title} — ${t.evidence[0]?.quote ?? t.body}`),
    sources,
    matchedInsightId: top[0]?.id,
  };
}
