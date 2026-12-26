import type { ReactNode } from "react";

export interface VerdoColumn {
  key: string;
  label: string;
  numeric?: boolean;
}

export default function VerdoTable({
  caption,
  columns,
  children,
}: {
  caption: string;
  columns: readonly VerdoColumn[];
  children: ReactNode;
}) {
  return (
    <div className="verdo-panel">
      <div className="table-scroll" tabIndex={0} role="region" aria-label={caption}>
        <table>
          <caption className="sr-only">{caption}</caption>
          <thead>
            <tr>
              {columns.map((col) => (
                <th key={col.key} scope="col" className={col.numeric ? "num" : undefined}>
                  {col.label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>{children}</tbody>
        </table>
      </div>
    </div>
  );
}
