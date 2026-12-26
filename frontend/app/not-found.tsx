import ActionLink from "@/components/ActionLink";
import { Tag } from "@/components/Tags";

export default function NotFound() {
  return (
    <section className="hero-panel" aria-label="Page not found">
      <div className="context-tags">
        <Tag tone="quiet">404</Tag>
        <Tag>Not found</Tag>
      </div>
      <h1>We could not find that page</h1>
      <p>
        The page or record you requested does not exist, or it may have been removed.
      </p>
      <div className="hero-actions">
        <ActionLink href="/" variant="pill" arrow="left" selfDescribing>
          Back to the brief
        </ActionLink>
      </div>
    </section>
  );
}
