import type { ReactNode } from "react";

export type DataTableColumn = {
  key?: string;
  label: string;
  className?: string;
  ariaSort?: "none" | "ascending" | "descending";
  header?: ReactNode;
};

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
  children,
}: DataTableContainerProps) {
  const captionText = caption ?? (labelledBy ? undefined : label);
  const tableLabelledBy = captionText ? undefined : labelledBy;

  return (
    <div
      className={className ? `table-scroll ${className}` : "table-scroll"}
      tabIndex={0}
      role="region"
      aria-labelledby={labelledBy}
      aria-label={label}
    >
      <table aria-labelledby={tableLabelledBy}>
        {captionText ? (
          <caption className={showCaption ? undefined : "sr-only"}>{captionText}</caption>
        ) : null}
        <thead>
          <tr>
            {columns.map((col) => (
              <th key={col.key ?? col.label} scope="col" className={col.className} aria-sort={col.ariaSort}>
                {col.header ?? col.label}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>{children}</tbody>
      </table>
    </div>
  );
}
