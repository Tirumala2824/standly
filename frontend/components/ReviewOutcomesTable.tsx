"use client";

import SortableTable, { type SortableColumn } from "./SortableTable";

export type QualityByKindRow = {
  kind: string;
  reviewed: number;
  accepted: number;
  dismissed: number;
  acceptance: number | null;
};

export default function ReviewOutcomesTable({
  rows,
  labelledBy,
}: {
  rows: readonly QualityByKindRow[];
  labelledBy: string;
}) {
  const columns: SortableColumn<QualityByKindRow>[] = [
    {
      key: "kind",
      label: "Insight type",
      sortType: "text",
      sortValue: (k) => k.kind.replace(/_/g, " "),
      render: (k) => k.kind.replace(/_/g, " "),
    },
    {
      key: "reviewed",
      label: "Reviewed",
      className: "num mono",
      sortType: "number",
      sortValue: (k) => k.reviewed,
      defaultDirection: "descending",
      render: (k) => k.reviewed,
    },
    {
      key: "accepted",
      label: "Accepted",
      className: "num mono",
      sortType: "number",
      sortValue: (k) => k.accepted,
      defaultDirection: "descending",
      render: (k) => k.accepted,
    },
    {
      key: "dismissed",
      label: "Dismissed",
      className: "num mono",
      sortType: "number",
      sortValue: (k) => k.dismissed,
      defaultDirection: "descending",
      render: (k) => k.dismissed,
    },
  ];

  return (
    <SortableTable
      labelledBy={labelledBy}
      rows={rows}
      columns={columns}
      rowKey={(k) => k.kind}
    />
  );
}
