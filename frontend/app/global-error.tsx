"use client";

import "./globals.css";
import "./product.css";

export default function GlobalError({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  return (
    <html lang="en">
      <body>
        <header className="topbar">
          <div className="topbar-inner">
            {/* Full-document navigation is intentional in global-error.tsx when the root layout fails */}
            {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
            <a href="/" className="brand">
              <span className="brand-mark" aria-hidden="true">
                <span />
                <span />
                <span />
              </span>
              <span className="brand-word">Verdo</span>
            </a>
          </div>
        </header>
        <main className="shell">
          <section className="hero-panel verdo-error-panel" role="alert" aria-live="assertive" aria-atomic="true" aria-label="Application error">
            <div className="context-tags">
              <span className="tag" data-tone="neg">
                Workspace error
              </span>
              {error.digest ? <span className="tag">Ref {error.digest}</span> : null}
            </div>
            <h1>Verdo could not finish loading</h1>
            <p>
              An unexpected error interrupted the carbon desk shell. Reload this view or return to the Verdo overview.
            </p>
            <div className="hero-actions form-actions">
              <button type="button" className="btn-ink" onClick={() => reset()}>
                Try again
              </button>
              {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
              <a href="/" className="back-pill">
                ← Back to Verdo overview
              </a>
            </div>
          </section>
        </main>
      </body>
    </html>
  );
}
