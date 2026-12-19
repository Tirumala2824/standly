import Link from "next/link";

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
        <span className="sticker coral">not permitted</span>
        <span className="sticker">{roleLabel}</span>
      </div>
      <h1>Access restricted for {resource}</h1>
      <p>
        Not permitted for role <strong>{roleLabel}</strong> — requires permission{" "}
        <code className="mono">{missingPermission}</code>.
      </p>
      <div style={{ marginTop: 18 }}>
        <Link href="/" className="back-pill" style={{ marginBottom: 0 }}>
          ← Return to brief
        </Link>
      </div>
    </section>
  );
}
