"use client";

import "./globals.css";
import "./verdo.css";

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
            {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
            <a href="/" className="brand" aria-label="Verdo home">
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
          <section className="verdo-state-box" role="alert" aria-label="Application error">
            <div className="context-tags">
              <span className="tag" data-tone="neg">
                Desk error
              </span>
              {error.digest ? <span className="tag">Ref {error.digest}</span> : null}
            </div>
            <h1>Verdo could not finish loading</h1>
            <p>
              Something unexpected interrupted the workspace. Retry loading or return to the daily carbon desk overview.
            </p>
            <div className="form-actions">
              <button type="button" className="btn-ink" onClick={() => reset()}>
                Try again
              </button>
              {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
              <a href="/" className="btn-ghost">
                Return to overview
              </a>
            </div>
          </section>
        </main>
      </body>
    </html>
  );
}
