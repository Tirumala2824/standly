"use client";

import Link from "next/link";
import { useMemo, useState } from "react";
import type { CallRecord } from "@/lib/types";
import { formatLabel, formatStamp } from "@/lib/brief";
import { Tag, callTone } from "./Tags";

export default function CallsExplorer({ calls }: { calls: CallRecord[] }) {
  const [statusFilter, setStatusFilter] = useState("all");
  const [query, setQuery] = useState("");

  const statuses = useMemo(() => {
    const counts = new Map<string, number>();
    for (const c of calls) {
      counts.set(c.status, (counts.get(c.status) ?? 0) + 1);
    }
    return Array.from(counts.entries()).sort((a, b) => b[1] - a[1]);
  }, [calls]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return calls.filter((c) => {
      if (statusFilter !== "all" && c.status !== statusFilter) return false;
      if (q) {
        const hay = `${c.id} ${c.employee_name} ${c.execution_id ?? ""} ${c.status}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [calls, query, statusFilter]);

  return (
    <div className="stack-lg">
      <div className="filter-bar">
        <div className="filter-pills">
          <button
            type="button"
            className={`filter-pill${statusFilter === "all" ? " active" : ""}`}
            onClick={() => setStatusFilter("all")}
          >
            All <span className="filter-count">{calls.length}</span>
          </button>
          {statuses.map(([st, count]) => (
            <button
              key={st}
              type="button"
              className={`filter-pill${statusFilter === st ? " active" : ""}`}
              onClick={() => setStatusFilter(st)}
            >
              {formatLabel(st)} <span className="filter-count">{count}</span>
            </button>
          ))}
        </div>

        <input
          type="search"
          className="filter-search"
          value={query}
          onChange={(ev) => setQuery(ev.target.value)}
          placeholder="Search calls"
          aria-label="Search calls"
        />
      </div>

      <section className="panel">
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Call</th>
                <th>Engineer</th>
                <th>Status</th>
                <th>Execution</th>
                <th>Source</th>
                <th>Logged</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((c) => (
                <tr key={c.id}>
                  <td className="mono">
                    <Link href={`/calls/${c.id}`}>#{c.id}</Link>
                  </td>
                  <td>{c.employee_name}</td>
                  <td>
                    <Tag tone={callTone(c.status)}>{formatLabel(c.status)}</Tag>
                  </td>
                  <td className="mono">{c.execution_id ?? ""}</td>
                  <td className="cell-muted">{c.has_transcript ? "Transcript" : "Structured only"}</td>
                  <td className="mono">{formatStamp(c.created_at)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
