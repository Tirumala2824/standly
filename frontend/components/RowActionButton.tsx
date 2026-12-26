"use client";

import { useId, type ButtonHTMLAttributes, type ReactNode } from "react";

export type RowActionButtonVariant = "ghost" | "ink";
export type RowActionButtonSize = "sm" | "md";

export type RowActionButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> & {
  children: ReactNode;
  /** Required entity context appended in .sr-only so repeated row controls have unique accessible names starting with the visible label. */
  entityContext: string;
  variant?: RowActionButtonVariant;
  size?: RowActionButtonSize;
  /** Marks the control busy (aria-busy="true") and disables it while an action is in flight. */
  pending?: boolean;
  /** Descriptive label shown while pending instead of an ambiguous ellipsis. */
  pendingLabel?: string;
  /** Visible explanation shown next to/below a disabled button and linked via aria-describedby. */
  disabledReason?: string;
};

/**
 * Shared row action button enforcing >= 24px minimum target height, unique accessible names
 * preserving Label in Name (WCAG 2.5.3), descriptive busy states (aria-busy), and visible
 * disabled reasons linked via aria-describedby.
 */
export default function RowActionButton({
  children,
  entityContext,
  variant = "ghost",
  size = "sm",
  pending = false,
  pendingLabel,
  disabledReason,
  disabled,
  type = "button",
  className,
  "aria-describedby": ariaDescribedBy,
  ...rest
}: RowActionButtonProps) {
  const reasonId = useId();
  const hasReason = Boolean(disabledReason);
  const describedBy = [ariaDescribedBy, hasReason ? reasonId : undefined].filter(Boolean).join(" ") || undefined;

  const variantClass = variant === "ink" ? "btn-ink" : "btn-ghost";
  const sizeClass = size === "sm" ? "btn-sm" : undefined;
  const classes = ["row-action-btn", variantClass, sizeClass, className].filter(Boolean).join(" ");

  const label = pending && pendingLabel ? pendingLabel : children;

  const button = (
    <button
      {...rest}
      type={type}
      className={classes}
      disabled={Boolean(disabled || pending)}
      aria-busy={pending}
      aria-describedby={describedBy}
    >
      {label}
      <span className="sr-only">{` ${entityContext}`}</span>
    </button>
  );

  if (!hasReason) {
    return button;
  }

  return (
    <span className="row-action-wrap">
      {button}
      <span id={reasonId} className="row-action-reason">
        {disabledReason}
      </span>
    </span>
  );
}
