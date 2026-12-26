"use client";

import { useEffect } from "react";
import "./globals.css";
import "./product.css";

export default function GlobalError({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  useEffect(() => {
    console.error("[Standly GlobalError]", {
      boundary: "global",
      name: error.name,
      message: error.message,
      digest: error.digest ?? null,
    });
  }, [error]);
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
              <span className="brand-word">Standly</span>
            </a>
          </div>
        </header>
        <main className="shell">
          <section className="hero-panel" role="alert" aria-label="Application error">
            <div className="context-tags">
              <span className="tag" data-tone="neg">
                Service issue
              </span>
              {error.digest ? <span className="tag">Ref {error.digest}</span> : null}
            </div>
            <h1>Standly could not finish loading</h1>
            <p>
              Something unexpected interrupted the page. Try reloading the view or return to the morning brief.
            </p>
            <div className="hero-actions form-actions">
              <button type="button" className="btn-ink" onClick={() => reset()}>
                Try again
              </button>
              {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
              <a href="/" className="back-pill">
                ← Back to the brief
              </a>
            </div>
          </section>
        </main>
      </body>
    </html>
  );
}
