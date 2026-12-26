"use client";

import { useEffect, useId, useRef, type ReactNode, type RefObject } from "react";

const FOCUSABLE_SELECTOR = [
  "a[href]",
  "button:not([disabled])",
  "textarea:not([disabled])",
  'input:not([disabled]):not([type="hidden"])',
  "select:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(", ");

function getFocusableElements(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter((el) => {
    if (el.getAttribute("aria-hidden") === "true") return false;
    const style = window.getComputedStyle(el);
    return style.display !== "none" && style.visibility !== "hidden";
  });
}

export type DetailDrawerProps = {
  /** Controls whether the drawer is open. */
  open: boolean;
  /** Called when the user closes the drawer via close button, Escape, or backdrop click. */
  onClose: () => void;
  /** Accessible dialog heading. */
  title: string;
  /** Optional eyebrow label rendered above the title (e.g. batch ID or MRV round). */
  eyebrow?: string;
  /** Optional short description bound via `aria-describedby`. */
  description?: string;
  /** Optional explicit trigger ref to restore focus to on close. Falls back to the active element at open time. */
  triggerRef?: RefObject<HTMLElement | null>;
  /** Main scrollable content inside the drawer. */
  children: ReactNode;
  /** Optional footer bar (e.g. an ApprovalBar or secondary actions). */
  footer?: ReactNode;
};

export default function DetailDrawer({
  open,
  onClose,
  title,
  eyebrow,
  description,
  triggerRef,
  children,
  footer,
}: DetailDrawerProps) {
  const titleId = useId();
  const descId = useId();
  const drawerRef = useRef<HTMLDivElement>(null);
  const closeBtnRef = useRef<HTMLButtonElement>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const onCloseRef = useRef(onClose);

  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    if (!open) return;

    const restoreTarget =
      triggerRef?.current ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null);
    previousFocusRef.current = restoreTarget;

    const drawerEl = drawerRef.current;
    if (closeBtnRef.current) {
      closeBtnRef.current.focus();
    } else if (drawerEl) {
      const focusables = getFocusableElements(drawerEl);
      (focusables[0] ?? drawerEl).focus();
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        onCloseRef.current();
        return;
      }

      if (event.key === "Tab" && drawerRef.current) {
        const focusables = getFocusableElements(drawerRef.current);
        if (focusables.length === 0) {
          event.preventDefault();
          drawerRef.current.focus();
          return;
        }
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        const active = document.activeElement as HTMLElement | null;

        if (event.shiftKey) {
          if (!active || active === first || !drawerRef.current.contains(active)) {
            event.preventDefault();
            last.focus();
          }
        } else if (!active || active === last || !drawerRef.current.contains(active)) {
          event.preventDefault();
          first.focus();
        }
      }
    };

    document.addEventListener("keydown", handleKeyDown, true);
    return () => {
      document.removeEventListener("keydown", handleKeyDown, true);
      if (restoreTarget && restoreTarget.isConnected) {
        restoreTarget.focus();
      }
    };
  }, [open, triggerRef]);

  if (!open) {
    return null;
  }

  return (
    <div
      className="verdo-drawer-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <div
        ref={drawerRef}
        className="verdo-drawer"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={description ? descId : undefined}
        tabIndex={-1}
      >
        <div className="verdo-drawer-head">
          <div>
            {eyebrow ? <span className="verdo-drawer-eyebrow">{eyebrow}</span> : null}
            <h2 id={titleId} className="verdo-drawer-title">
              {title}
            </h2>
            {description ? (
              <p id={descId} className="verdo-drawer-desc">
                {description}
              </p>
            ) : null}
          </div>
          <button
            ref={closeBtnRef}
            type="button"
            className="btn-ghost verdo-drawer-close"
            onClick={onClose}
            aria-label={`Close ${title}`}
          >
            Close
          </button>
        </div>

        <div className="verdo-drawer-body">{children}</div>

        {footer ? <div className="verdo-drawer-footer">{footer}</div> : null}
      </div>
    </div>
  );
}
