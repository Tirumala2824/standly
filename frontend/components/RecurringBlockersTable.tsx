"use client";

import Link from "next/link";
import { useState } from "react";
import EvidenceQuotes from "./Evidence";
import { StateChip } from "./InsightCard";
import SortableTable, { type SortableColumn } from "./SortableTable";
import { Tag, severityTone } from "./Tags";
import { formatShortDate } from "@/lib/brief";
import type { Insight } from "@/lib/types";

const RESOLUTION: Record<string, string> = {
  credential: "Find who owns access for this system and ask them for a date; if nobody does, name an owner.",
  access: "Confirm who approves access and whether a temporary account would unblock the work.",
  api: "Agree the interface (fields, errors, auth) in a short sync, then unblock both sides with a stub.",
  environment: "Check whether a shared environment issue affects others too before treating it as one person's blocker.",
};

function suggestion(text: string): string {
  const t = text.toLowerCase();
  if (/credential|password|key|token/.test(t)) return RESOLUTION.credential;
  if (/access|approval|permission|vpn/.test(t)) return RESOLUTION.access;
  if (/api|contract|schema|documentation|requirements/.test(t)) return RESOLUTION.api;
  if (/staging|environment|server|deploy|database/.test(t)) return RESOLUTION.environment;
  return "Ask who can unblock this, and whether anything else is waiting on it.";
}

export default function RecurringBlockersTable({
  insights,
  date,
  labelledBy,
  expandable = false,
}: {
  insights: readonly Insight[];
  date: string;
  labelledBy: string;
  expandable?: boolean;
}) {
  const [expandedIds, setExpandedIds] = useState<Set<string>>(() => new Set());

  function toggleRow(id: string) {
    setExpandedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  const columns: SortableColumn<Insight>[] = [
    {
      key: "engineer",
      label: "Engineer",
      cellClassName: "cell-name cell-nowrap",
      sortType: "text",
      sortValue: (i) => i.employees[0] ?? "",
      render: (i) => i.employees[0] ?? "—",
    },
    {
      key: "quote",
      label: expandable ? "Latest quote" : "Blocker, latest wording",
      sortType: "text",
      sortValue: (i) => i.evidence[i.evidence.length - 1]?.quote ?? "",
      render: (i) => {
        const quote = i.evidence[i.evidence.length - 1]?.quote ?? "";
        return (
          <div className="cell-truncate" style={expandable ? { maxWidth: 220 } : undefined} title={quote}>
            <Link href={`/items/${i.id}?date=${date}`}>“{quote}”</Link>
          </div>
        );
      },
    },
    {
      key: "days",
      label: "Days",
      className: "num mono",
      sortType: "number",
      sortValue: (i) => i.days_reported ?? 0,
      defaultDirection: "descending",
      render: (i) =>
        expandable ? (
          <Tag tone={severityTone(i.severity)}>{i.days_reported} days</Tag>
        ) : (
          i.days_reported
        ),
    },
    {
      key: "since",
      label: "Since",
      className: "mono",
      sortType: "date",
      sortValue: (i) => i.first_seen ?? null,
      render: (i) => formatShortDate(i.first_seen ?? null),
    },
    {
      key: "state",
      label: expandable ? "State" : "Decision",
      cellClassName: "cell-nowrap",
      sortType: "text",
      sortValue: (i) => i.state ?? "open",
      render: (i) => <StateChip state={i.state} />,
    },
    ...(expandable
      ? [
          {
            key: "evidence",
            label: "Evidence",
            className: "cell-actions",
            sortable: false,
            render: (i: Insight) => {
              const open = expandedIds.has(String(i.id));
              const who = i.employees[0] ?? "blocker";
              return (
                <button
                  type="button"
                  className="btn-ghost btn-sm"
                  aria-expanded={open}
                  aria-label={
                    open
                      ? `Hide evidence for ${who}`
                      : `Evidence (${i.evidence.length}) — show resolution for ${who}`
                  }
                  onClick={() => toggleRow(String(i.id))}
                >
                  {open ? "Hide" : `Evidence (${i.evidence.length})`}
                </button>
              );
            },
          },
        ]
      : []),
  ];

  return (
    <SortableTable
      labelledBy={labelledBy}
      rows={insights}
      columns={columns}
      rowKey={(i) => i.id}
      defaultSort={{ key: "days", direction: "descending" }}
      renderExpandedRow={
        expandable
          ? (i) => {
              if (!expandedIds.has(String(i.id))) return null;
              return (
                <div>
                  <EvidenceQuotes evidence={i.evidence} />
                  <p className="next-step">
                    <strong>Possible resolution:</strong> {suggestion(i.evidence.map((e) => e.quote).join(" "))}{" "}
                    <span className="cell-muted">Suggestion only.</span>
                  </p>
                </div>
              );
            }
          : undefined
      }
    />
  );
}
