"use client";

import { useState } from "react";
import CommitmentActions from "./CommitmentActions";
import SortableTable, { type SortableColumn } from "./SortableTable";
import { Tag, commitmentTone } from "./Tags";
import { formatLabel, formatShortDate } from "@/lib/brief";
import type { Commitment } from "@/lib/types";

const STEP_LABEL: Record<string, string> = {
  open: "Created",
  in_progress: "In progress",
  blocked: "Blocked",
  reported_done: "Reported done",
  verified: "Lead verified",
};

function latestStepText(c: Commitment): { day: string | null; summary: string } {
  const events = c.events ?? [];
  if (events.length === 0) return { day: null, summary: "—" };
  const last = events[events.length - 1];
  const label = STEP_LABEL[last.status] ?? formatLabel(last.status);
  const detail = last.actor !== "standly" ? `by ${last.actor}` : (last.note ?? "").replace(/^[a-z ]+: /, "");
  const suffix = detail ? ` — ${detail}` : "";
  return {
    day: last.day ?? null,
    summary: `${formatShortDate(last.day)} · ${label}${suffix}`,
  };
}

export default function CommitmentsTable({
  commitments,
  canAct,
}: {
  commitments: readonly Commitment[];
  canAct: boolean;
}) {
  const [expandedIds, setExpandedIds] = useState<Set<number>>(() => new Set());

  function toggleHistory(id: number) {
    setExpandedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  const columns: SortableColumn<Commitment>[] = [
    {
      key: "engineer",
      label: "Engineer",
      cellClassName: "cell-name cell-nowrap",
      sortType: "text",
      sortValue: (c) => c.employee_name,
      render: (c) => c.employee_name,
    },
    {
      key: "commitment",
      label: "Commitment",
      sortType: "text",
      sortValue: (c) => c.description,
      render: (c) => (
        <div className="cell-truncate" title={c.blocker ? `${c.description} (Blocked: ${c.blocker})` : c.description}>
          <span>{c.description}</span>
          {c.blocker ? <span className="explain">Blocked: “{c.blocker}”</span> : null}
        </div>
      ),
    },
    {
      key: "status",
      label: "Status",
      cellClassName: "cell-nowrap",
      sortType: "text",
      sortValue: (c) => (c.verified ? "lead verified" : formatLabel(c.effective_status)),
      render: (c) => (
        <span style={{ display: "inline-flex", alignItems: "center", gap: 6, flexWrap: "nowrap" }}>
          <Tag tone={commitmentTone(c.effective_status)}>{formatLabel(c.effective_status)}</Tag>
          {c.verified ? <Tag tone="pos">Lead verified{c.verified_by ? ` · ${c.verified_by}` : ""}</Tag> : null}
        </span>
      ),
    },
    {
      key: "due",
      label: "Due",
      className: "num mono",
      sortType: "date",
      sortValue: (c) => c.expected_date ?? null,
      render: (c) => (c.expected_date ? formatShortDate(c.expected_date) : "—"),
    },
    {
      key: "history",
      label: "Latest step",
      sortType: "date",
      sortValue: (c) => latestStepText(c).day,
      defaultDirection: "descending",
      render: (c) => {
        const events = c.events ?? [];
        const { summary } = latestStepText(c);
        const open = expandedIds.has(c.id);
        return (
          <div style={{ display: "inline-flex", alignItems: "center", gap: 6, maxWidth: 280 }}>
            <span className="cell-muted cell-truncate" style={{ maxWidth: 220 }} title={summary}>
              {summary}
            </span>
            {events.length > 1 ? (
              <button
                type="button"
                className="btn-ghost btn-sm"
                aria-expanded={open}
                aria-label={
                  open
                    ? `Hide history for ${c.employee_name}`
                    : `${events.length} steps — show full history for ${c.employee_name}`
                }
                onClick={() => toggleHistory(c.id)}
              >
                {open ? "Hide" : `${events.length} steps`}
              </button>
            ) : null}
          </div>
        );
      },
    },
    {
      key: "actions",
      label: "Actions",
      className: "cell-actions",
      sortable: false,
      render: (c) => <CommitmentActions id={c.id} status={c.status} verified={c.verified} canAct={canAct} />,
    },
  ];

  return (
    <SortableTable
      label="Commitments"
      rows={commitments}
      columns={columns}
      rowKey={(c) => c.id}
      defaultSort={{ key: "due", direction: "ascending" }}
      renderExpandedRow={(c) => {
        if (!expandedIds.has(c.id)) return null;
        return (
          <ol className="commit-steps" aria-label={`History for ${c.employee_name}`}>
            {(c.events ?? []).map((e) => (
              <li key={e.id} className="commit-step" data-status={e.status}>
                <span className="day">{formatShortDate(e.day)}</span>
                <span className="st">{STEP_LABEL[e.status] ?? formatLabel(e.status)}</span>
                <span className="why">
                  {e.actor !== "standly" ? `by ${e.actor}` : (e.note ?? "").replace(/^[a-z ]+: /, "")}
                </span>
              </li>
            ))}
          </ol>
        );
      }}
    />
  );
}
