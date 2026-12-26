import { Children, type ReactNode } from "react";
import EmptyFilterState, { type EmptyFilterStateProps } from "@/components/EmptyFilterState";

export type DataTableColumn = {
  key?: string;
  label: string;
  className?: string;
};

export type DataTableEmptyStateConfig = EmptyFilterStateProps;

type AccessibleNameProps =
  | { labelledBy: string; label?: never }
  | { label: string; labelledBy?: never };

export type DataTableContainerProps = AccessibleNameProps & {
  /** Column headers rendered inside `<thead>` with `scope="col"`. */
  columns: readonly DataTableColumn[];
  /** Optional explicit table caption. Defaults to `label` (visually hidden) when `labelledBy` is not provided. */
  caption?: string;
  /** Whether to visually show the `<caption>`. Defaults to `false` (`.sr-only`). */
  showCaption?: boolean;
  /** Optional extra CSS classes for the `.table-scroll` container. */
  className?: string;
  /** Optional Verdo empty-filter recovery configuration rendered when the table has zero rows. */
  emptyState?: DataTableEmptyStateConfig;
  /** Explicit empty flag; defaults to `Children.count(children) === 0` when `emptyState` is provided. */
  isEmpty?: boolean;
  /** Optional screen-reader status announcement (e.g. visible row count after filtering). */
  statusAnnouncement?: string;
  /** Table body rows (`<tr>` elements) rendered inside `<tbody>`. */
  children: ReactNode;
};

export default function DataTableContainer({
  labelledBy,
  label,
  columns,
  caption,
  showCaption = false,
  className,
  emptyState,
  isEmpty,
  statusAnnouncement,
  children,
}: DataTableContainerProps) {
  const captionText = caption ?? (labelledBy ? undefined : label);
  const tableLabelledBy = captionText ? undefined : labelledBy;
  const resolvedEmpty = isEmpty ?? Children.count(children) === 0;

  if (resolvedEmpty && emptyState) {
    return (
      <div
        className={className ? `table-scroll ${className}` : "table-scroll"}
        role="region"
        aria-labelledby={labelledBy}
        aria-label={label}
      >
        <EmptyFilterState {...emptyState} />
      </div>
    );
  }

  return (
    <div
      className={className ? `table-scroll ${className}` : "table-scroll"}
      tabIndex={0}
      role="region"
      aria-labelledby={labelledBy}
      aria-label={label}
    >
      {statusAnnouncement ? (
        <div className="sr-only" role="status" aria-live="polite" aria-atomic="true">
          {statusAnnouncement}
        </div>
      ) : null}
      <table aria-labelledby={tableLabelledBy}>
        {captionText ? (
          <caption className={showCaption ? undefined : "sr-only"}>{captionText}</caption>
        ) : null}
        <thead>
          <tr>
            {columns.map((col) => (
              <th key={col.key ?? col.label} scope="col" className={col.className}>
                {col.label}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>{children}</tbody>
      </table>
    </div>
  );
}
