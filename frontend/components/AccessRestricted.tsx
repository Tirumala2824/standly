import ActionLink from "./ActionLink";
import { Tag } from "./Tags";

export default function AccessRestricted({
  roleLabel,
  missingPermission,
  resource,
}: {
  roleLabel: string;
  missingPermission: string;
  resource: string;
}) {
  return (
    <section className="hero-panel" aria-label="Access restricted">
      <div className="context-tags">
        <Tag tone="neg">Not permitted</Tag>
        <Tag>{roleLabel}</Tag>
      </div>
      <h1>{resource} is not available to your role</h1>
      <p>
        {roleLabel} does not have the <code className="mono">{missingPermission}</code> permission. Ask an admin if you need it.
      </p>
      <div className="hero-actions">
        <ActionLink href="/" variant="pill" arrow="left" selfDescribing>
          Back to the brief
        </ActionLink>
      </div>
    </section>
  );
}
