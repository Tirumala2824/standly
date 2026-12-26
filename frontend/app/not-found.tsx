import Link from "next/link";
import StatusTag from "@/components/verdo/StatusTag";

export default function NotFound() {
  return (
    <section className="verdo-state-box" aria-label="Record not found">
      <div className="context-tags">
        <StatusTag tone="quiet">404</StatusTag>
        <StatusTag tone="none">Not found</StatusTag>
      </div>
      <h1>Record or route not found</h1>
      <p>
        The requested Verdo carbon desk screen or source-evidence identifier does not exist in the current ledger.
      </p>
      <div className="form-actions">
        <Link href="/" className="btn-ink">
          Return to daily overview
        </Link>
        <Link href="/audit" className="btn-ghost">
          Open audit log
        </Link>
      </div>
    </section>
  );
}
