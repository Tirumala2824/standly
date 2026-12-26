"use client";

import Link from "next/link";

export default function VerdoError({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  return (
    <section className="panel" style={{ marginTop: 24 }} aria-labelledby="verdo-error-h">
      <div className="panel-head">
        <h1 id="verdo-error-h">Verdo Offline Ledger Error</h1>
        <span className="source-badge" data-source="simulated">
          offline facade
        </span>
      </div>
      <p className="panel-sub" role="alert">
        {error.message || "Unable to load the synthetic carbon ledger."}
      </p>
      <div style={{ display: "flex", gap: 12, marginTop: 16 }}>
        <button type="button" className="btn-primary" onClick={reset}>
          Retry query
        </button>
        <Link href="/verdo" className="btn-ghost">
          Return to Verdo desk
        </Link>
      </div>
    </section>
  );
}
