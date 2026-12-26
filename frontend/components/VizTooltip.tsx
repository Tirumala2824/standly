"use client";

import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

const VIEWPORT_MARGIN = 12;
const TRIGGER_GAP = 10;
const HOVER_CLOSE_DELAY_MS = 140;

type Placement = "top" | "bottom";

type Coords = {
  top: number;
  left: number;
  placement: Placement;
};

function computeCoords(anchorRect: DOMRect, tipWidth: number, tipHeight: number): Coords {
  const vw = window.innerWidth;
  const vh = window.innerHeight;

  const centeredLeft = anchorRect.left + anchorRect.width / 2 - tipWidth / 2;
  const left = Math.max(VIEWPORT_MARGIN, Math.min(centeredLeft, vw - tipWidth - VIEWPORT_MARGIN));

  const topAbove = anchorRect.top - tipHeight - TRIGGER_GAP;
  const topBelow = anchorRect.bottom + TRIGGER_GAP;

  let placement: Placement = "top";
  let top = topAbove;

  if (topAbove < VIEWPORT_MARGIN && topBelow + tipHeight <= vh - VIEWPORT_MARGIN) {
    placement = "bottom";
    top = topBelow;
  } else if (topAbove < VIEWPORT_MARGIN) {
    // Neither side fits cleanly; pick the side with more space without covering the trigger.
    const spaceAbove = anchorRect.top - VIEWPORT_MARGIN;
    const spaceBelow = vh - anchorRect.bottom - VIEWPORT_MARGIN;
    if (spaceBelow >= spaceAbove) {
      placement = "bottom";
      top = Math.min(topBelow, Math.max(VIEWPORT_MARGIN, vh - tipHeight - VIEWPORT_MARGIN));
    } else {
      placement = "top";
      top = Math.max(VIEWPORT_MARGIN, topAbove);
    }
  }

  return { top, left, placement };
}

export type VizTooltipCardProps = {
  id: string;
  open: boolean;
  anchorEl: Element | null;
  title?: ReactNode;
  children: ReactNode;
  meta?: ReactNode;
  showDismissHint?: boolean;
  reducedMotion?: boolean;
  onMouseEnter?: () => void;
  onMouseLeave?: () => void;
};

/**
 * Portal-rendered floating tooltip surface with viewport collision flipping (WCAG 2.2 SC 1.4.13 & SC 2.4.11).
 * Pointer-hoverable so moving the cursor from the trigger onto the tooltip keeps it open.
 */
export function VizTooltipCard({
  id,
  open,
  anchorEl,
  title,
  children,
  meta,
  showDismissHint = true,
  reducedMotion = false,
  onMouseEnter,
  onMouseLeave,
}: VizTooltipCardProps) {
  const cardRef = useRef<HTMLDivElement | null>(null);

  const reposition = useCallback(() => {
    const card = cardRef.current;
    if (!open || !anchorEl || !card) return;
    const anchorRect = anchorEl.getBoundingClientRect();
    if (anchorRect.width === 0 && anchorRect.height === 0) return;
    const tipRect = card.getBoundingClientRect();
    const tipWidth = tipRect.width || 272;
    const tipHeight = tipRect.height || 76;
    const coords = computeCoords(anchorRect, tipWidth, tipHeight);
    card.style.top = `${Math.round(coords.top)}px`;
    card.style.left = `${Math.round(coords.left)}px`;
    card.style.visibility = "visible";
    card.dataset.placement = coords.placement;
  }, [anchorEl, open]);

  useLayoutEffect(() => {
    if (!open || !anchorEl) return;
    reposition();
  }, [anchorEl, open, reposition, title, children, meta]);

  useEffect(() => {
    if (!open || !anchorEl) return;
    const onUpdate = () => reposition();
    window.addEventListener("scroll", onUpdate, true);
    window.addEventListener("resize", onUpdate);
    return () => {
      window.removeEventListener("scroll", onUpdate, true);
      window.removeEventListener("resize", onUpdate);
    };
  }, [anchorEl, open, reposition]);

  if (!open || !anchorEl || typeof document === "undefined") {
    return null;
  }

  const initialStyle: CSSProperties = {
    position: "fixed",
    top: "-9999px",
    left: "-9999px",
    visibility: "hidden",
  };

  return createPortal(
    <div
      ref={cardRef}
      id={id}
      role="tooltip"
      className="viz-tooltip"
      data-placement="top"
      data-reduced-motion={reducedMotion ? "true" : undefined}
      style={initialStyle}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
      {title || showDismissHint ? (
        <div className="viz-tooltip-head">
          {title ? <span className="viz-tooltip-title">{title}</span> : <span />}
          {showDismissHint ? <span className="viz-tooltip-hint">Esc to dismiss</span> : null}
        </div>
      ) : null}
      <div className="viz-tooltip-body">{children}</div>
      {meta ? <div className="viz-tooltip-meta">{meta}</div> : null}
    </div>,
    document.body,
  );
}

export type ActiveTooltipTarget<K extends string | number> = {
  key: K;
  anchor: Element;
};

/**
 * Shared WCAG 2.2 SC 1.4.13 tooltip state controller for multi-target visualizations
 * (grids, dependency graphs) as well as single triggers.
 */
export function useVizTooltip<K extends string | number = string>() {
  const tooltipId = useId();
  const [target, setTarget] = useState<ActiveTooltipTarget<K> | null>(null);
  const closeTimerRef = useRef<number | null>(null);
  const pointerOverTriggerRef = useRef(false);
  const pointerOverTooltipRef = useRef(false);
  const focusedKeyRef = useRef<K | null>(null);

  const clearCloseTimer = useCallback(() => {
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  }, []);

  const dismiss = useCallback(() => {
    clearCloseTimer();
    setTarget(null);
  }, [clearCloseTimer]);

  const scheduleClose = useCallback(() => {
    clearCloseTimer();
    closeTimerRef.current = window.setTimeout(() => {
      closeTimerRef.current = null;
      if (!pointerOverTriggerRef.current && !pointerOverTooltipRef.current && focusedKeyRef.current === null) {
        setTarget(null);
      }
    }, HOVER_CLOSE_DELAY_MS);
  }, [clearCloseTimer]);

  const openFor = useCallback(
    (key: K, anchor: Element) => {
      clearCloseTimer();
      setTarget({ key, anchor });
    },
    [clearCloseTimer],
  );

  const onTriggerEnter = useCallback(
    (key: K, anchor: Element) => {
      pointerOverTriggerRef.current = true;
      openFor(key, anchor);
    },
    [openFor],
  );

  const onTriggerLeave = useCallback(() => {
    pointerOverTriggerRef.current = false;
    scheduleClose();
  }, [scheduleClose]);

  const onTriggerFocus = useCallback(
    (key: K, anchor: Element) => {
      focusedKeyRef.current = key;
      openFor(key, anchor);
    },
    [openFor],
  );

  const onTriggerBlur = useCallback(() => {
    focusedKeyRef.current = null;
    scheduleClose();
  }, [scheduleClose]);

  const onTooltipEnter = useCallback(() => {
    pointerOverTooltipRef.current = true;
    clearCloseTimer();
  }, [clearCloseTimer]);

  const onTooltipLeave = useCallback(() => {
    pointerOverTooltipRef.current = false;
    scheduleClose();
  }, [scheduleClose]);

  useEffect(() => {
    if (!target) return;
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.stopPropagation();
        dismiss();
      }
    };
    document.addEventListener("keydown", onKeyDown, true);
    return () => document.removeEventListener("keydown", onKeyDown, true);
  }, [dismiss, target]);

  useEffect(() => () => clearCloseTimer(), [clearCloseTimer]);

  return {
    tooltipId,
    target,
    open: target !== null,
    openFor,
    dismiss,
    onTriggerEnter,
    onTriggerLeave,
    onTriggerFocus,
    onTriggerBlur,
    onTooltipEnter,
    onTooltipLeave,
    getDescribedBy: (key: K) => (target?.key === key ? tooltipId : undefined),
  };
}

export type VizTooltipProps = {
  /** Tooltip body content. If omitted or falsy, children render without a tooltip. */
  content?: ReactNode;
  /** Optional bold header row in the tooltip card. */
  title?: ReactNode;
  /** Optional muted metadata line in the tooltip card. */
  meta?: ReactNode;
  /** Show the "Esc to dismiss" badge. Defaults to true. */
  showDismissHint?: boolean;
  /** Make the wrapper span keyboard-focusable (use for non-interactive triggers like Tags or table cells). */
  focusable?: boolean;
  /** Optional className on the inline trigger wrapper. */
  className?: string;
  /** Render-prop or ReactNode children. */
  children:
    | ReactNode
    | ((triggerProps: {
        "aria-describedby"?: string;
        onMouseEnter: (ev: MouseEvent<HTMLElement>) => void;
        onMouseLeave: () => void;
        onFocus: (ev: FocusEvent<HTMLElement>) => void;
        onBlur: () => void;
      }) => ReactNode);
};

/**
 * Reusable accessible tooltip primitive (WCAG 2.2 SC 1.4.13).
 * Opens on hover and keyboard focus, stays open when the pointer moves onto the tooltip,
 * and dismisses on Escape without moving focus. Never attaches native HTML `title`.
 */
export default function VizTooltip({
  content,
  title,
  meta,
  showDismissHint = true,
  focusable = false,
  className,
  children,
}: VizTooltipProps) {
  const tip = useVizTooltip<"single">();

  if (!content) {
    return typeof children === "function"
      ? (children({
          onMouseEnter: () => {},
          onMouseLeave: () => {},
          onFocus: () => {},
          onBlur: () => {},
        }) as ReactNode)
      : children;
  }

  const triggerProps = {
    "aria-describedby": tip.getDescribedBy("single"),
    onMouseEnter: (ev: MouseEvent<HTMLElement>) => tip.onTriggerEnter("single", ev.currentTarget),
    onMouseLeave: () => tip.onTriggerLeave(),
    onFocus: (ev: FocusEvent<HTMLElement>) => tip.onTriggerFocus("single", ev.currentTarget),
    onBlur: () => tip.onTriggerBlur(),
  };

  return (
    <>
      {typeof children === "function" ? (
        children(triggerProps)
      ) : (
        <span
          className={className ? `viz-tooltip-trigger ${className}` : "viz-tooltip-trigger"}
          tabIndex={focusable ? 0 : undefined}
          {...triggerProps}
        >
          {children}
        </span>
      )}
      <VizTooltipCard
        id={tip.tooltipId}
        open={tip.open}
        anchorEl={tip.target?.anchor ?? null}
        title={title}
        meta={meta}
        showDismissHint={showDismissHint}
        onMouseEnter={tip.onTooltipEnter}
        onMouseLeave={tip.onTooltipLeave}
      >
        {content}
      </VizTooltipCard>
    </>
  );
}
