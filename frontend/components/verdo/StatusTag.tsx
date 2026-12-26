import type { ReactNode } from "react";

export type StatusTone = "pos" | "warn" | "neg" | "quiet" | "none";

export function formatStatusLabel(value: string): string {
  return value
    .replace(/_/g, " ")
    .replace(/\b\w/g, (char) => char.toUpperCase());
}

export function statusToTone(status: string): StatusTone {
  switch (status) {
    case "verified":
    case "available":
    case "settled":
    case "retired":
    case "active":
    case "approved":
    case "approval_approved":
    case "mrv_verified":
      return "pos";
    case "pending_review":
    case "low_stock":
    case "allocated":
    case "pending_settlement":
    case "open":
    case "pending_approval":
    case "submitted":
    case "verification_due":
    case "field_audit":
    case "review_due":
    case "onboarding":
    case "pending":
    case "medium":
    case "retirement_submitted":
    case "batch_allocated":
    case "order_created":
      return "warn";
    case "flagged":
    case "on_hold":
    case "held":
    case "high":
    case "approval_held":
      return "neg";
    default:
      return "quiet";
  }
}

export default function StatusTag({
  tone,
  status,
  children,
  title,
}: {
  tone?: StatusTone;
  status?: string;
  children?: ReactNode;
  title?: string;
}) {
  const resolvedTone = tone ?? (status ? statusToTone(status) : "none");
  const label = children ?? (status ? formatStatusLabel(status) : "");

  return (
    <span className="tag" data-tone={resolvedTone} title={title}>
      {label}
    </span>
  );
}
