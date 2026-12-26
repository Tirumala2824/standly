"use client";

import { usePathname, useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import type { AskAnswer } from "@/lib/data";
import EvidenceLink from "./EvidenceLink";
import StatusTag from "./StatusTag";

const SAMPLE_PROMPTS = [
  "pending approvals",
  "batches on hold",
  "Scope 3 flagged emissions",
  "MRV canopy anomaly",
  "Nordic Rail orders",
];

export default function AskDeskClient({ answer }: { answer: AskAnswer }) {
  const router = useRouter();
  const pathname = usePathname() ?? "/ask";
  const [query, setQuery] = useState(answer.query);
  const [isPending, startTransition] = useTransition();

  function runQuery(nextQuery: string) {
    const cleaned = nextQuery.trim();
    setQuery(cleaned);
    const target = cleaned ? `${pathname}?q=${encodeURIComponent(cleaned)}` : pathname;
    startTransition(() => {
      router.replace(target, { scroll: false });
    });
  }

  function handleSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    runQuery(query);
  }

  return (
    <div className="stack-lg">
      <section className="verdo-panel" aria-label="Ask the carbon desk">
        <form className="ask-form" onSubmit={handleSubmit} role="search">
          <label htmlFor="ask-desk-input" className="sr-only">
            Query Verdo carbon desk records
          </label>
          <input
            id="ask-desk-input"
            type="search"
            className="ask-input"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Ask about pending approvals, flagged inventories, credit batches, or MRV anomalies"
          />
          <button type="submit" className="btn-ink" disabled={isPending}>
            {isPending ? "Searching..." : "Query desk"}
          </button>
        </form>

        <div className="verdo-pills-group" role="group" aria-label="Suggested desk queries">
          {SAMPLE_PROMPTS.map((prompt) => (
            <button
              key={prompt}
              type="button"
              className={`verdo-pill${answer.query.toLowerCase() === prompt.toLowerCase() ? " active" : ""}`}
              aria-pressed={answer.query.toLowerCase() === prompt.toLowerCase()}
              onClick={() => runQuery(prompt)}
            >
              {prompt}
            </button>
          ))}
        </div>
      </section>

      <section className="verdo-panel" aria-label="Grounded desk answer">
        <div className="verdo-panel-head">
          <h2 role="status" aria-live="polite" aria-atomic="true">
            {answer.headline}
          </h2>
          <StatusTag tone="quiet">Seeded ledger only</StatusTag>
        </div>

        {answer.findings.length > 0 ? (
          <ul className="ask-findings">
            {answer.findings.map((finding) => (
              <li key={`${finding.evidenceId}-${finding.text}`}>
                <span>{finding.text}</span>
                <EvidenceLink
                  evidenceId={finding.evidenceId}
                  context={finding.text}
                  showId
                >
                  {finding.metric}
                </EvidenceLink>
              </li>
            ))}
          </ul>
        ) : (
          <p style={{ color: "var(--ink-2)", margin: "0 0 12px" }}>
            Try querying by registry name (Verra, Puro, Gold Standard, Isometric), Scope 1/2/3, or pending approvals.
          </p>
        )}

        {answer.citations.length > 0 ? (
          <div>
            <h3 style={{ fontSize: 13, color: "var(--muted)", marginBottom: 10 }}>
              Cited source evidence ({answer.citations.length})
            </h3>
            <div className="citation-grid">
              {answer.citations.map((ev) => (
                <article key={ev.id} className="citation-item">
                  <div className="citation-meta">
                    <EvidenceLink evidenceId={ev.id} context={ev.title}>
                      {ev.id} · {ev.issuer}
                    </EvidenceLink>
                    <span>{ev.metricValue}</span>
                  </div>
                  <p className="citation-quote">{ev.excerpt}</p>
                </article>
              ))}
            </div>
          </div>
        ) : null}
      </section>
    </div>
  );
}
