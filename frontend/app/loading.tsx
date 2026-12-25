import { Tag } from "@/components/Tags";

export default function Loading() {
  return (
    <section className="hero-panel" role="status" aria-live="polite" aria-label="Loading">
      <div className="context-tags">
        <Tag tone="quiet">Loading</Tag>
      </div>
      <h1>Loading standup brief…</h1>
      <p>Fetching the latest updates, commitments, and team status.</p>
    </section>
  );
}
