import Link from "next/link";
import type { ReactNode } from "react";

export default function EvidenceLink({
  evidenceId,
  children,
  context,
  showId = false,
  className,
}: {
  evidenceId: string;
  children: ReactNode;
  context: string;
  showId?: boolean;
  className?: string;
}) {
  return (
    <Link
      href={`/evidence/${encodeURIComponent(evidenceId)}`}
      className={className ? `evidence-link ${className}` : "evidence-link"}
    >
      <span>{children}</span>
      {showId ? <span className="evidence-id">{evidenceId}</span> : null}
      <span className="sr-only">{` (Inspect source evidence ${evidenceId} for ${context})`}</span>
    </Link>
  );
}
