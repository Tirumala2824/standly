"use client";

import ActionLink from "@/components/ActionLink";
import { VizTooltipCard, useVizTooltip } from "@/components/VizTooltip";
import { useMemo, useState } from "react";
import { formatShortDate } from "@/lib/brief";
import { useReducedMotion } from "@/lib/useReducedMotion";
import { useRovingFocus } from "@/lib/useRovingFocus";
import type { DependencyGraphData, GraphEdge } from "@/lib/types";

const NODE_W = 140;
const NODE_H = 30;
const COL_GAP = 72;
const ROW_GAP = 16;
const TOP = 40;
const LEFT = 20;

type Pos = { x: number; y: number };

function key(e: GraphEdge) {
  return `${e.from_id}-${e.to_id}`;
}

/**
 * Who is waiting on whom, from stored blocker/dependency statements only. Every edge is backed by a
 * cited update; nothing is inferred from co-mentions. Mutual waits (potential circular dependencies)
 * are drawn in red.
 */
export default function DependencyGraph({
  graph,
  callByUpdate,
}: {
  graph: DependencyGraphData;
  callByUpdate?: Record<number, number | null>;
}) {
  const firstMutual = graph.edges.find((e) => e.mutual);
  const [selected, setSelected] = useState<string | null>(firstMutual ? key(firstMutual) : graph.edges[0] ? key(graph.edges[0]) : null);
  const roving = useRovingFocus<SVGGElement>({ count: graph.edges.length, initialIndex: 0, loop: true });
  const tooltip = useVizTooltip<string>();
  const reducedMotion = useReducedMotion();

  const layout = useMemo(() => {
    const teams = new Map<string, { id: number; name: string }[]>();
    for (const n of graph.nodes) {
      const t = n.team || "Other";
      if (!teams.has(t)) teams.set(t, []);
      teams.get(t)!.push(n);
    }
    const cols = Array.from(teams.entries()).sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0]));
    const pos = new Map<number, Pos>();
    cols.forEach(([, members], ci) => {
      members
        .sort((a, b) => a.name.localeCompare(b.name))
        .forEach((m, ri) => pos.set(m.id, { x: LEFT + ci * (NODE_W + COL_GAP), y: TOP + ri * (NODE_H + ROW_GAP) }));
    });
    const rows = Math.max(1, ...cols.map(([, m]) => m.length));
    return {
      cols: cols.map(([name], ci) => ({ name, x: LEFT + ci * (NODE_W + COL_GAP) })),
      pos,
      width: LEFT * 2 + cols.length * NODE_W + Math.max(0, cols.length - 1) * COL_GAP + 60,
      height: TOP + rows * (NODE_H + ROW_GAP) + 20,
    };
  }, [graph.nodes]);

  const hot = useMemo(() => new Set(graph.edges.filter((e) => e.mutual).flatMap((e) => [e.from_id, e.to_id])), [graph.edges]);
  const active = graph.edges.find((e) => key(e) === selected) ?? null;
  const tooltipEdge = useMemo(
    () => (tooltip.target ? graph.edges.find((e) => key(e) === tooltip.target?.key) ?? null : null),
    [graph.edges, tooltip.target],
  );

  if (graph.edges.length === 0) {
    return <div className="empty-box">No one reported waiting on a teammate in the last three days.</div>;
  }

  function path(e: GraphEdge): string {
    const a = layout.pos.get(e.from_id)!;
    const b = layout.pos.get(e.to_id)!;
    const ay = !e.mutual
      ? a.y + NODE_H / 2
      : a.y === b.y
        ? a.y + 2
        : a.y < b.y
          ? a.y + 1
          : a.y + NODE_H - 1;
    const by = !e.mutual
      ? b.y + NODE_H / 2
      : a.y === b.y
        ? b.y + NODE_H - 2
        : a.y < b.y
          ? b.y + 1
          : b.y + NODE_H - 1;
    if (a.x === b.x) {
      const x = a.x + NODE_W;
      const bend = 40 + Math.abs(by - ay) * 0.25;
      return `M ${x} ${ay} C ${x + bend} ${ay}, ${x + bend} ${by}, ${x + 4} ${by}`;
    }
    const forward = b.x > a.x;
    const x1 = forward ? a.x + NODE_W : a.x;
    const x2 = forward ? b.x - 4 : b.x + NODE_W + 4;
    const mid = (x1 + x2) / 2;
    return `M ${x1} ${ay} C ${mid} ${ay}, ${mid} ${by}, ${x2} ${by}`;
  }

  return (
    <div className="graph-wrap">
      <div className="graph-canvas" tabIndex={0} aria-label="Dependency map, scroll to see all teams">
        <svg
          width={layout.width}
          height={layout.height}
          viewBox={`0 0 ${layout.width} ${layout.height}`}
          role="group"
          aria-label={`Dependency map: ${graph.edges.length} stated waits between ${graph.nodes.length} people`}
        >
          <defs>
            <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
              <path d="M 0 0 L 10 5 L 0 10 z" fill="#52525b" />
            </marker>
            <marker id="arrow-hot" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
              <path d="M 0 0 L 10 5 L 0 10 z" fill="#dc2626" />
            </marker>
          </defs>
          {layout.cols.map((c) => (
            <text key={c.name} className="g-col-label" x={c.x} y={22}>
              {c.name.toUpperCase()}
            </text>
          ))}
          {graph.edges.map((e, idx) => {
            const k = key(e);
            const label = `${e.from} is waiting on ${e.to} (${e.mutual ? "mutual wait" : "one-way wait"}): ${e.subject || "their input"}`;
            return (
              <g
                key={k}
                ref={roving.registerItem(idx)}
                className="g-edge-group"
                role="button"
                tabIndex={roving.getTabIndex(idx)}
                aria-pressed={selected === k}
                aria-label={label}
                aria-describedby={tooltip.getDescribedBy(k)}
                onClick={(ev) => {
                  setSelected(k);
                  roving.setActiveIndex(idx);
                  tooltip.openFor(k, ev.currentTarget);
                }}
                onMouseEnter={(ev) => tooltip.onTriggerEnter(k, ev.currentTarget)}
                onMouseLeave={() => tooltip.onTriggerLeave()}
                onFocus={(ev) => {
                  roving.setActiveIndex(idx);
                  tooltip.onTriggerFocus(k, ev.currentTarget);
                }}
                onBlur={() => tooltip.onTriggerBlur()}
                onKeyDown={(ev) => {
                  if (ev.key === "Enter" || ev.key === " ") {
                    ev.preventDefault();
                    setSelected(k);
                    tooltip.openFor(k, ev.currentTarget);
                    return;
                  }
                  roving.handleKeyDown(idx, ev);
                }}
              >
                <path className="g-edge-hit" d={path(e)} />
                <path
                  className="g-edge"
                  d={path(e)}
                  data-mutual={e.mutual}
                  data-active={selected === k}
                  markerEnd={e.mutual ? "url(#arrow-hot)" : "url(#arrow)"}
                />
              </g>
            );
          })}
          {graph.nodes.map((n) => {
            const p = layout.pos.get(n.id)!;
            return (
              <g key={n.id} className="g-node" data-hot={hot.has(n.id)} transform={`translate(${p.x} ${p.y})`}>
                <rect width={NODE_W} height={NODE_H} rx={8} />
                <text x={10} y={19}>
                  {n.name.length > 19 ? `${n.name.slice(0, 18)}…` : n.name}
                </text>
              </g>
            );
          })}
        </svg>
      </div>

      <aside className="graph-side" aria-live="polite">
        {active ? (
          <>
            <h3>
              {active.from} → {active.to}
            </h3>
            <p style={{ margin: "0 0 8px" }}>
              Waiting for <strong>{active.subject || "their input"}</strong>.{" "}
              {active.mutual ? (
                <span style={{ color: "var(--neg-text)" }}>{active.to} is also waiting on {active.from}: a potential circular dependency.</span>
              ) : (
                <span className="cell-muted">One direction only; treat as unconfirmed until reviewed.</span>
              )}
            </p>
            <ul className="quote-list">
              {active.evidence.map((ev) => {
                const callId = ev.call_id ?? callByUpdate?.[ev.update_id];
                return (
                  <li key={ev.update_id}>
                    <span className="quote-meta">
                      {callId ? (
                        <ActionLink
                          variant="meta"
                          href={`/calls/${callId}`}
                          srContext={`update from ${active.from} on ${formatShortDate(ev.update_date)}`}
                        >
                          #{ev.update_id}
                        </ActionLink>
                      ) : (
                        `#${ev.update_id}`
                      )}{" "}
                      · {formatShortDate(ev.update_date)}
                    </span>
                    <span className="quote-text">“{ev.quote}”</span>
                  </li>
                );
              })}
            </ul>
          </>
        ) : (
          <p className="cell-muted">Select a relationship to see the statements behind it.</p>
        )}
        <div className="legend">
          <span><i />waiting on</span>
          <span><i className="mutual" />waiting on each other</span>
        </div>
        <details style={{ marginTop: 12 }}>
          <summary className="cell-muted">All {graph.edges.length} stated waits</summary>
        <ul className="edge-list" aria-label="All stated waits">
          {graph.edges.map((e) => (
            <li key={key(e)}>
              <button type="button" aria-pressed={selected === key(e)} onClick={() => setSelected(key(e))}>
                {e.mutual ? "⇄ " : "→ "}
                {e.from} on {e.to}
              </button>
            </li>
          ))}
        </ul>
        </details>
      </aside>
      <VizTooltipCard
        id={tooltip.tooltipId}
        open={tooltip.open && tooltipEdge !== null}
        anchorEl={tooltip.target?.anchor ?? null}
        title={tooltipEdge ? `${tooltipEdge.from} → ${tooltipEdge.to}` : undefined}
        meta={
          tooltipEdge
            ? tooltipEdge.mutual
              ? "Mutual wait · potential circular dependency"
              : "One-way wait · unconfirmed until reviewed"
            : undefined
        }
        reducedMotion={reducedMotion}
        onMouseEnter={tooltip.onTooltipEnter}
        onMouseLeave={tooltip.onTooltipLeave}
      >
        {tooltipEdge ? `Waiting on ${tooltipEdge.subject || "their input"}` : null}
      </VizTooltipCard>
    </div>
  );
}
