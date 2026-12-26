"use client";

import { useCallback, useRef, useState, type KeyboardEvent } from "react";

export type UseRovingFocusOptions = {
  /** Total number of navigable items in the container. */
  count: number;
  /** Number of columns for 2D grid navigation. Defaults to 1 (1D list/graph). */
  cols?: number;
  /** Initial tab-stop index. Defaults to 0. */
  initialIndex?: number;
  /** Wrap around when moving past the start or end. Defaults to true. */
  loop?: boolean;
};

/**
 * Roving tabIndex hook for 1D graph/list and 2D grid visualizations (WCAG 2.2 SC 2.1.1).
 * Tab enters the container once at the active item; Arrow keys, Home, and End move focus.
 */
export function useRovingFocus<T extends Element = HTMLElement>({
  count,
  cols = 1,
  initialIndex = 0,
  loop = true,
}: UseRovingFocusOptions) {
  const safeInitial = count > 0 ? Math.max(0, Math.min(initialIndex, count - 1)) : 0;
  const [activeIndex, setActiveIndex] = useState<number>(safeInitial);
  const itemRefs = useRef<Array<T | null>>([]);

  const clampedActive = count > 0 ? Math.max(0, Math.min(activeIndex, count - 1)) : 0;

  const registerItem = useCallback(
    (index: number) => (node: T | null) => {
      itemRefs.current[index] = node;
    },
    [],
  );

  const focusIndex = useCallback(
    (next: number) => {
      if (count <= 0) return;
      const bounded = Math.max(0, Math.min(next, count - 1));
      setActiveIndex(bounded);
      const target = itemRefs.current[bounded];
      if (target && "focus" in target && typeof (target as unknown as HTMLElement).focus === "function") {
        (target as unknown as HTMLElement).focus();
      }
    },
    [count],
  );

  const getTabIndex = useCallback(
    (index: number): 0 | -1 => (index === clampedActive ? 0 : -1),
    [clampedActive],
  );

  const handleKeyDown = useCallback(
    (index: number, ev: KeyboardEvent) => {
      if (count <= 0) return;

      const isGrid = cols > 1;
      let next: number | null = null;

      if (isGrid) {
        const rows = Math.ceil(count / cols);
        const row = Math.floor(index / cols);
        const col = index % cols;

        switch (ev.key) {
          case "ArrowRight": {
            const nextCol = loop ? (col + 1) % cols : Math.min(cols - 1, col + 1);
            next = Math.min(count - 1, row * cols + nextCol);
            break;
          }
          case "ArrowLeft": {
            const prevCol = loop ? (col - 1 + cols) % cols : Math.max(0, col - 1);
            next = Math.min(count - 1, row * cols + prevCol);
            break;
          }
          case "ArrowDown": {
            const nextRow = loop ? (row + 1) % rows : Math.min(rows - 1, row + 1);
            next = Math.min(count - 1, nextRow * cols + col);
            break;
          }
          case "ArrowUp": {
            const prevRow = loop ? (row - 1 + rows) % rows : Math.max(0, row - 1);
            next = Math.min(count - 1, prevRow * cols + col);
            break;
          }
          case "Home":
            next = ev.ctrlKey || ev.metaKey ? 0 : row * cols;
            break;
          case "End":
            next = ev.ctrlKey || ev.metaKey ? count - 1 : Math.min(count - 1, row * cols + cols - 1);
            break;
          default:
            return;
        }
      } else {
        switch (ev.key) {
          case "ArrowRight":
          case "ArrowDown":
            next = loop ? (index + 1) % count : Math.min(count - 1, index + 1);
            break;
          case "ArrowLeft":
          case "ArrowUp":
            next = loop ? (index - 1 + count) % count : Math.max(0, index - 1);
            break;
          case "Home":
            next = 0;
            break;
          case "End":
            next = count - 1;
            break;
          default:
            return;
        }
      }

      if (next !== null) {
        ev.preventDefault();
        focusIndex(next);
      }
    },
    [cols, count, focusIndex, loop],
  );

  return {
    activeIndex: clampedActive,
    setActiveIndex,
    focusIndex,
    getTabIndex,
    registerItem,
    handleKeyDown,
  };
}
