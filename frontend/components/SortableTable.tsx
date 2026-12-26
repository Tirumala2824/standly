"use client";

import { Fragment, useMemo, useState, type ReactNode } from "react";
import DataTableContainer, { type DataTableColumn } from "./DataTableContainer";

export type SortDirection = "ascending" | "descending";
export type SortType = "text" | "number" | "date" | "custom";
export type SortPrimitive = string | number | Date | boolean | null | undefined;

export type SortableColumn<T> = {
  key: string;
  label: string;
  /** CSS class applied to both `<th>` and `<td>` (e.g. `"num"`, `"mono"`). */
  className?: string;
  /** Optional CSS class applied only to `<td>`. */
  cellClassName?: string;
  /** Whether this column can be sorted. Defaults to `true` when `sortValue` or `sortCompare` is supplied. */
  sortable?: boolean;
  /** Sorting algorithm used with `sortValue`. Defaults to `"text"`. */
  sortType?: SortType;
  /** Extracts the sortable value from a row. */
  sortValue?: (row: T) => SortPrimitive;
  /** Custom comparator for `sortType: "custom"` (or overrides `sortValue`). */
  sortCompare?: (a: T, b: T) => number;
  /** Initial direction when first activating this column. Defaults to `"ascending"`. */
  defaultDirection?: SortDirection;
  /** Cell renderer for this column. */
  render: (row: T) => ReactNode;
};

type AccessibleNameProps =
  | { labelledBy: string; label?: never }
  | { label: string; labelledBy?: never };

export type SortableTableProps<T> = AccessibleNameProps & {
  rows: readonly T[];
  columns: readonly SortableColumn<T>[];
  rowKey: (row: T) => string | number;
  rowClassName?: (row: T) => string | undefined;
  defaultSort?: { key: string; direction: SortDirection };
  /** Apply compact operational table styling (6px 10px padding, 32px sticky header, 32–36px single-line rows). Defaults to `true`. */
  compact?: boolean;
  caption?: string;
  showCaption?: boolean;
  className?: string;
  /** Optional content rendered in a full-width `<tr className="table-expanded-row">` immediately after the row. */
  renderExpandedRow?: (row: T) => ReactNode | null | undefined;
  /** Optional empty state rendered when `rows.length === 0`. */
  empty?: ReactNode;
};

function isEmptySortValue(value: SortPrimitive): boolean {
  if (value === null || value === undefined) return true;
  if (typeof value === "string") return value.trim() === "";
  if (typeof value === "number") return Number.isNaN(value);
  if (value instanceof Date) return Number.isNaN(value.getTime());
  return false;
}

function toTimestamp(value: SortPrimitive): number | null {
  if (value instanceof Date) {
    const ms = value.getTime();
    return Number.isNaN(ms) ? null : ms;
  }
  if (typeof value === "number") return Number.isNaN(value) ? null : value;
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (!trimmed) return null;
    const parsed = Date.parse(trimmed);
    return Number.isNaN(parsed) ? null : parsed;
  }
  return null;
}

function compareValues(a: SortPrimitive, b: SortPrimitive, sortType: SortType): number {
  if (sortType === "number") {
    const na = typeof a === "number" ? a : Number(a);
    const nb = typeof b === "number" ? b : Number(b);
    if (Number.isNaN(na) && Number.isNaN(nb)) return 0;
    if (Number.isNaN(na)) return 1;
    if (Number.isNaN(nb)) return -1;
    return na - nb;
  }

  if (sortType === "date") {
    const da = toTimestamp(a);
    const db = toTimestamp(b);
    if (da === null && db === null) return 0;
    if (da === null) return 1;
    if (db === null) return -1;
    return da - db;
  }

  if (typeof a === "boolean" && typeof b === "boolean") {
    return Number(a) - Number(b);
  }

  return String(a).localeCompare(String(b), undefined, { numeric: true, sensitivity: "base" });
}

function SortIcon({ direction }: { direction: "none" | SortDirection }) {
  if (direction === "ascending") {
    return (
      <svg aria-hidden="true" className="sort-icon" viewBox="0 0 12 12" width="12" height="12" fill="none">
        <path d="M3.25 7.25L6 4.25L8.75 7.25" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (direction === "descending") {
    return (
      <svg aria-hidden="true" className="sort-icon" viewBox="0 0 12 12" width="12" height="12" fill="none">
        <path d="M3.25 4.75L6 7.75L8.75 4.75" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  return (
    <svg aria-hidden="true" className="sort-icon sort-icon-idle" viewBox="0 0 12 12" width="12" height="12" fill="none">
      <path
        d="M3.75 4.5L6 2.25L8.25 4.5M3.75 7.5L6 9.75L8.25 7.5"
        stroke="currentColor"
        strokeWidth="1.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export default function SortableTable<T>({
  rows,
  columns,
  rowKey,
  rowClassName,
  defaultSort,
  compact = true,
  labelledBy,
  label,
  caption,
  showCaption,
  className,
  renderExpandedRow,
  empty,
}: SortableTableProps<T>) {
  const [sortState, setSortState] = useState<{ key: string; direction: SortDirection } | null>(defaultSort ?? null);

  const sortedRows = useMemo(() => {
    if (!sortState) return rows;
    const activeCol = columns.find((c) => c.key === sortState.key);
    if (!activeCol) return rows;
    const isSortable = activeCol.sortable ?? Boolean(activeCol.sortValue || activeCol.sortCompare);
    if (!isSortable) return rows;

    const dirMultiplier = sortState.direction === "ascending" ? 1 : -1;
    const sortType = activeCol.sortType ?? "text";

    return [...rows].sort((rowA, rowB) => {
      if (activeCol.sortCompare) {
        return activeCol.sortCompare(rowA, rowB) * dirMultiplier;
      }
      if (!activeCol.sortValue) return 0;
      const valA = activeCol.sortValue(rowA);
      const valB = activeCol.sortValue(rowB);
      const emptyA = isEmptySortValue(valA);
      const emptyB = isEmptySortValue(valB);
      if (emptyA && emptyB) return 0;
      if (emptyA) return 1;
      if (emptyB) return -1;
      return compareValues(valA, valB, sortType) * dirMultiplier;
    });
  }, [rows, columns, sortState]);

  function toggleSort(col: SortableColumn<T>) {
    setSortState((prev) => {
      if (prev && prev.key === col.key) {
        return {
          key: col.key,
          direction: prev.direction === "ascending" ? "descending" : "ascending",
        };
      }
      return {
        key: col.key,
        direction: col.defaultDirection ?? "ascending",
      };
    });
  }

  if (rows.length === 0 && empty) {
    return <>{empty}</>;
  }

  const tableColumns: DataTableColumn[] = columns.map((col) => {
    const isSortable = col.sortable ?? Boolean(col.sortValue || col.sortCompare);
    if (!isSortable) {
      return {
        key: col.key,
        label: col.label,
        className: col.className,
      };
    }

    const isActive = sortState?.key === col.key;
    const ariaSort: "none" | SortDirection = isActive ? sortState.direction : "none";

    return {
      key: col.key,
      label: col.label,
      className: col.className,
      ariaSort,
      header: (
        <button
          type="button"
          className="sort-btn"
          data-active={isActive ? "true" : "false"}
          onClick={() => toggleSort(col)}
        >
          <span>{col.label}</span>
          <SortIcon direction={ariaSort} />
        </button>
      ),
    };
  });

  const combinedClassName = [compact ? "table-compact" : undefined, className].filter(Boolean).join(" ") || undefined;
  const accessibleNameProps = labelledBy ? { labelledBy } : { label: label! };

  return (
    <DataTableContainer
      {...accessibleNameProps}
      columns={tableColumns}
      caption={caption}
      showCaption={showCaption}
      className={combinedClassName}
    >
      {sortedRows.map((row) => {
        const key = rowKey(row);
        const expanded = renderExpandedRow ? renderExpandedRow(row) : null;
        return (
          <Fragment key={key}>
            <tr className={rowClassName ? rowClassName(row) : undefined}>
              {columns.map((col) => {
                const tdClass = [col.className, col.cellClassName].filter(Boolean).join(" ") || undefined;
                return (
                  <td key={col.key} className={tdClass}>
                    {col.render(row)}
                  </td>
                );
              })}
            </tr>
            {expanded ? (
              <tr className="table-expanded-row">
                <td colSpan={columns.length}>{expanded}</td>
              </tr>
            ) : null}
          </Fragment>
        );
      })}
    </DataTableContainer>
  );
}
