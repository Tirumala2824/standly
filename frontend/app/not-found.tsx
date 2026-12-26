import ActionLink from "@/components/ActionLink";
import { Tag } from "@/components/Tags";

export default function NotFound() {
  return (
    <section className="hero-panel verdo-error-panel" aria-label="Ledger record not found">
      <div className="context-tags">
        <Tag tone="quiet">404</Tag>
        <Tag>Not found</Tag>
      </div>
      <h1>Ledger record or view not found</h1>
      <p>
        The requested Verdo carbon desk route or ledger identifier does not exist in this workspace.
      </p>
      <div className="hero-actions">
        <ActionLink href="/" variant="pill" arrow="left" selfDescribing>
          Back to Verdo overview
        </ActionLink>
      </div>
    </section>
  );
}
