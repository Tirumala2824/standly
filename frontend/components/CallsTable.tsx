"use client";

import Link from "next/link";
import ActionLink from "./ActionLink";
import CancelCallButton from "./CancelCallButton";
import SortableTable, { type SortableColumn } from "./SortableTable";
import { Tag, callTone } from "./Tags";
import { formatLabel, formatShortDate, formatStamp } from "@/lib/brief";
import { SOURCE_LABEL } from "@/lib/labels";
import type { CallRecord } from "@/lib/types";

const TERMINAL_STATUSES = new Set(["completed", "failed", "no_answer", "busy", "no_response", "cancelled"]);
const FALLBACK_STATUSES = new Set(["failed", "no_answer", "busy", "no_response", "cancelled", "dry_run"]);

export default function CallsTable({
  calls,
  sessionName,
  canCall,
}: {
  calls: readonly CallRecord[];
  sessionName: string;
  canCall: boolean;
}) {
  const columns: SortableColumn<CallRecord>[] = [
    {
      key: "id",
      label: "Call",
      className: "mono",
      sortType: "number",
      sortValue: (c) => c.id,
      defaultDirection: "descending",
      render: (c) => (
        <ActionLink
          variant="meta"
          href={`/calls/${c.id}`}
          srContext={`call with ${c.employee_name} on ${formatShortDate(c.call_date)}`}
        >
          #{c.id}
        </ActionLink>
      ),
    },
    {
      key: "employee",
      label: "Engineer",
      cellClassName: "cell-name cell-nowrap",
      sortType: "text",
      sortValue: (c) => c.employee_name,
      render: (c) => c.employee_name,
    },
    {
      key: "source",
      label: "Source",
      cellClassName: "cell-nowrap",
      sortType: "text",
      sortValue: (c) => SOURCE_LABEL[c.source] ?? c.source,
      render: (c) => (
        <span className="source-badge" data-source={c.source}>
          {SOURCE_LABEL[c.source] ?? c.source}
        </span>
      ),
    },
    {
      key: "status",
      label: "Status",
      sortType: "text",
      sortValue: (c) => formatLabel(c.status),
      render: (c) => (
        <>
          <Tag tone={callTone(c.status)}>{formatLabel(c.status)}</Tag>
          {c.retry_eligible ? <span className="explain">retry eligible</span> : null}
          {c.error ? <span className="explain">{c.error}</span> : null}
        </>
      ),
    },
    {
      key: "processing",
      label: "Processing",
      sortType: "text",
      sortValue: (c) => formatLabel(c.processing_status),
      render: (c) => (
        <>
          {c.processing_status === "failed" ? (
            <Tag tone="neg">Failed</Tag>
          ) : (
            <span className="cell-muted">{formatLabel(c.processing_status)}</span>
          )}
          {c.update_id ? <span className="explain">update #{c.update_id}</span> : null}
          {c.processing_error ? <span className="explain">{c.processing_error}</span> : null}
        </>
      ),
    },
    {
      key: "duration",
      label: "Duration",
      className: "num mono",
      sortType: "number",
      sortValue: (c) => c.duration_seconds ?? null,
      defaultDirection: "descending",
      render: (c) => (c.duration_seconds != null ? `${Math.round(c.duration_seconds)}s` : "–"),
    },
    {
      key: "day",
      label: "Day",
      className: "mono",
      sortType: "date",
      sortValue: (c) => c.call_date,
      defaultDirection: "descending",
      render: (c) => formatShortDate(c.call_date),
    },
    {
      key: "execution_id",
      label: "Execution id",
      className: "mono",
      cellClassName: "cell-muted",
      sortType: "text",
      sortValue: (c) => c.execution_id,
      render: (c) => (
        <span title={c.last_synced_at ? `last synced ${formatStamp(c.last_synced_at)}` : undefined}>
          {c.execution_id}
        </span>
      ),
    },
    {
      key: "actions",
      label: "Actions",
      className: "cell-actions",
      sortable: false,
      render: (c) => {
        const isOwnCall = c.employee_name.toLowerCase() === sessionName.toLowerCase();
        const canCancel = !TERMINAL_STATUSES.has(c.status) && (canCall || isOwnCall);
        const showFallback = !c.update_id && FALLBACK_STATUSES.has(c.status);
        return (
          <div className="cell-actions-row">
            {canCancel ? <CancelCallButton callId={c.id} compact /> : null}
            {showFallback ? (
              <Link href={`/calls/${c.id}#text-fallback`} className="btn-ghost btn-sm">
                Text standup
              </Link>
            ) : null}
            {!canCancel && !showFallback ? <span className="cell-muted">–</span> : null}
          </div>
        );
      },
    },
  ];

  return (
    <SortableTable
      label="Standup calls"
      rows={calls}
      columns={columns}
      rowKey={(c) => c.id}
    />
  );
}
