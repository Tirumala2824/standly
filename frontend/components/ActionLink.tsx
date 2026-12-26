import Link from "next/link";
import type { ComponentProps, ReactNode } from "react";

export type ActionLinkVariant = "muted" | "card" | "pill" | "explain" | "meta";

type ContextProps =
  | {
      /** Screen-reader context appended after the visible label so the accessible name starts with the visible text. */
      srContext: string;
      selfDescribing?: false;
    }
  | {
      /** Explicitly opt out of srContext for unique navigation links whose visible label is already self-describing. */
      selfDescribing: true;
      srContext?: never;
    };

export type ActionLinkProps = Omit<ComponentProps<typeof Link>, "children"> &
  ContextProps & {
    children: ReactNode;
    variant?: ActionLinkVariant;
    /** Optional decorative directional arrow rendered with aria-hidden="true". */
    arrow?: "left" | "right";
  };

/**
 * Shared standalone link primitive enforcing WCAG 2.2 SC 2.5.8 (>= 24x24 CSS px target size),
 * SC 2.4.4 (Link Purpose in Context), and SC 2.5.3 (Label in Name).
 * Do not use for inline prose links inside narrative sentences.
 */
export default function ActionLink({
  children,
  variant = "meta",
  arrow,
  srContext,
  selfDescribing: _selfDescribing,
  className,
  ...rest
}: ActionLinkProps) {
  void _selfDescribing;
  const classes = ["action-link", `action-link--${variant}`, className].filter(Boolean).join(" ");

  return (
    <Link {...rest} className={classes}>
      {arrow === "left" ? <span aria-hidden="true">←</span> : null}
      {children}
      {srContext ? <span className="sr-only">{` ${srContext}`}</span> : null}
      {arrow === "right" ? <span aria-hidden="true">→</span> : null}
    </Link>
  );
}
