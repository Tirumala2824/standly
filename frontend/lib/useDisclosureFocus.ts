"use client";

import { useEffect, useRef, type RefObject } from "react";

export type FocusTarget<T extends HTMLElement = HTMLElement> =
  | RefObject<T | null>
  | (() => T | null);

export interface UseDisclosureFocusOptions {
  /** Whether the inline form or dismissible panel is currently open. */
  open: boolean;
  /**
   * Optional key identifying the active disclosure when switching between sibling
   * panels without closing first (e.g. account row ID or review mode).
   */
  openKey?: string | number | null;
  /** Ref to the open panel container element. */
  containerRef: RefObject<HTMLElement | null>;
  /** Element to focus when the panel opens (used when focusOnOpen is true). */
  initialFocus?: FocusTarget;
  /** Trigger or fallback element to focus when the panel closes. */
  returnFocus: FocusTarget;
  /** Callback invoked when Escape is pressed inside the open container. */
  onClose: () => void;
  /** Whether opening should move focus to initialFocus. Defaults to true. */
  focusOnOpen?: boolean;
  /**
   * When true, defers calling .focus() on returnFocus until pending clears so
   * browsers do not silently drop focus on disabled buttons during transitions.
   */
  pending?: boolean;
}

function resolveTarget(target?: FocusTarget): HTMLElement | null {
  if (!target) return null;
  return typeof target === "function" ? target() : target.current;
}

function isNativelyDisabled(el: HTMLElement): boolean {
  if ("disabled" in el && Boolean((el as HTMLButtonElement).disabled)) {
    return true;
  }
  return typeof el.matches === "function" && el.matches(":disabled");
}

function focusIfAvailable(el: HTMLElement | null): boolean {
  if (!el || !el.isConnected || isNativelyDisabled(el)) {
    return false;
  }
  el.focus();
  return true;
}

/**
 * Shared disclosure focus hook for inline forms and dismissible panels (WCAG 2.2 SC 2.4.3).
 *
 * - Guards initial mount so components mounted closed never steal focus.
 * - Optionally focuses initialFocus on open (or when openKey changes while open).
 * - Handles Escape inside containerRef (ignoring IME composition) without stopping propagation.
 * - Restores focus to returnFocus on close only when focus was inside the container or fell
 *   to document.body, waiting for pending/disabled transitions to finish first.
 */
export function useDisclosureFocus({
  open,
  openKey = null,
  containerRef,
  initialFocus,
  returnFocus,
  onClose,
  focusOnOpen = true,
  pending = false,
}: UseDisclosureFocusOptions): void {
  const prevOpenRef = useRef(open);
  const prevOpenKeyRef = useRef(openKey);
  const pendingRestoreRef = useRef(false);
  const closedByEscapeRef = useRef(false);

  const onCloseRef = useRef(onClose);
  const initialFocusRef = useRef(initialFocus);
  const returnFocusRef = useRef(returnFocus);

  useEffect(() => {
    onCloseRef.current = onClose;
    initialFocusRef.current = initialFocus;
    returnFocusRef.current = returnFocus;
  }, [onClose, initialFocus, returnFocus]);

  // Handle Escape inside the open container without blocking global Escape listeners.
  useEffect(() => {
    if (!open) return;
    const container = containerRef.current;
    if (!container) return;

    const handleKeyDown = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape" || ev.isComposing) return;
      closedByEscapeRef.current = true;
      onCloseRef.current();
    };

    container.addEventListener("keydown", handleKeyDown);
    return () => container.removeEventListener("keydown", handleKeyDown);
  }, [open, openKey, containerRef]);

  // Manage focus transfer on open and transition-aware focus restoration on close.
  useEffect(() => {
    const wasOpen = prevOpenRef.current;
    const prevOpenKey = prevOpenKeyRef.current;
    prevOpenRef.current = open;
    prevOpenKeyRef.current = openKey;

    if (open) {
      pendingRestoreRef.current = false;
      closedByEscapeRef.current = false;
      const openedNow = !wasOpen || openKey !== prevOpenKey;
      if (openedNow && focusOnOpen) {
        focusIfAvailable(resolveTarget(initialFocusRef.current));
      }
      return;
    }

    if (wasOpen) {
      const active = document.activeElement;
      const container = containerRef.current;
      const focusWasInsideOrLost =
        closedByEscapeRef.current ||
        !active ||
        active === document.body ||
        active === document.documentElement ||
        Boolean(container && container.contains(active));

      if (focusWasInsideOrLost) {
        pendingRestoreRef.current = true;
      }
    }

    if (pendingRestoreRef.current && !pending) {
      const target = resolveTarget(returnFocusRef.current);
      const active = document.activeElement;
      const container = containerRef.current;
      const canRestore =
        closedByEscapeRef.current ||
        !active ||
        active === document.body ||
        active === document.documentElement ||
        active === target ||
        Boolean(container && container.contains(active));

      if (!canRestore) {
        pendingRestoreRef.current = false;
        closedByEscapeRef.current = false;
        return;
      }

      if (focusIfAvailable(target)) {
        pendingRestoreRef.current = false;
        closedByEscapeRef.current = false;
      } else if (!target || !target.isConnected) {
        // Target is no longer in the DOM (e.g. parent card unmounted); stop waiting.
        pendingRestoreRef.current = false;
        closedByEscapeRef.current = false;
      }
    }
  }, [open, openKey, pending, focusOnOpen, containerRef]);
}
