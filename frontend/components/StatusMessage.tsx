"use client";

export type StatusMessageKind = "ok" | "err" | "info";

export type StatusMessageValue = {
  kind: StatusMessageKind;
  text: string;
};

export type StatusMessageProps = {
  message: StatusMessageValue | null;
  as?: "div" | "span";
  id?: string;
  className?: string;
};

/**
 * Persistent local ARIA live region for form and action feedback.
 * Stays mounted in the DOM when empty (visually collapsed via `.sr-only`) so
 * screen readers reliably announce subsequent text updates without moving focus.
 */
export default function StatusMessage({
  message,
  as = "div",
  id,
  className,
}: StatusMessageProps) {
  const Tag = as;
  const text = message?.text ?? "";
  const hasMessage = text.length > 0;
  const isError = hasMessage && message?.kind === "err";

  const classes = hasMessage
    ? ["msg", message?.kind, className].filter(Boolean).join(" ")
    : "sr-only";

  return (
    <Tag
      id={id}
      className={classes}
      role={isError ? "alert" : "status"}
      aria-live={isError ? "assertive" : "polite"}
      aria-atomic="true"
    >
      {text}
    </Tag>
  );
}
