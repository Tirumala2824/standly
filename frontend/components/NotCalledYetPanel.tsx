"use client";

import { useState } from "react";
import BatchCallControl from "./BatchCallControl";
import CallControls from "./CallControls";

export type NotCalledYetItem = {
  employeeId: number;
  employeeName: string;
  team: string;
  callingWindowStart: string;
  callingWindowEnd: string;
  consent: boolean;
  skippingToday: boolean;
};

const DEFAULT_VISIBLE_ROWS = 8;

export default function NotCalledYetPanel({
  items,
  canCall,
  isToday,
  team,
}: {
  items: NotCalledYetItem[];
  canCall: boolean;
  isToday: boolean;
  team?: string;
}) {
  const [expanded, setExpanded] = useState(false);
  const hasOverflow = items.length > DEFAULT_VISIBLE_ROWS;
  const visibleItems = expanded ? items : items.slice(0, DEFAULT_VISIBLE_ROWS);
  const hiddenCount = items.length - DEFAULT_VISIBLE_ROWS;

  return (
    <section className="panel" aria-labelledby="notcalled-h">
      <div className="panel-head">
        <h2 id="notcalled-h">Not called yet</h2>
        <span className="count">{items.length}</span>
      </div>

      {canCall && isToday && items.length > 0 ? (
        <div className="batch-panel-slot">
          <BatchCallControl
            label="Call all eligible"
            team={team || undefined}
          />
        </div>
      ) : null}

      {items.length === 0 ? (
        <div className="empty-box">Everyone eligible has been called.</div>
      ) : (
        <>
          <ul className="side-list">
            {visibleItems.map((p) => (
              <li key={p.employeeId}>
                <div className="side-row">
                  <div>
                    <span className="side-title">{p.employeeName}</span>
                    <span className="side-sub">
                      {p.team || "No team"} · window {p.callingWindowStart}–{p.callingWindowEnd}
                    </span>
                  </div>
                  {isToday ? (
                    <CallControls
                      employeeId={p.employeeId}
                      employeeName={p.employeeName}
                      consent={p.consent}
                      canCall={canCall}
                      skipping={p.skippingToday}
                    />
                  ) : null}
                </div>
              </li>
            ))}
          </ul>

          {hasOverflow ? (
            <div className="batch-expand-row">
              <button
                type="button"
                className="btn-ghost btn-sm"
                aria-expanded={expanded}
                onClick={() => setExpanded((prev) => !prev)}
              >
                {expanded
                  ? "Show fewer"
                  : `Show all ${items.length} uncalled (${hiddenCount} more)`}
              </button>
            </div>
          ) : null}
        </>
      )}
    </section>
  );
}
