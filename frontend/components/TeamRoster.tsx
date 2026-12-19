"use client";

import { useMemo, useState } from "react";
import CallButton from "./CallButton";
import { parseTeam } from "@/lib/brief";
import type { Employee } from "@/lib/types";

export default function TeamRoster({ employees }: { employees: Employee[] }) {
  const [teamFilter, setTeamFilter] = useState("all");
  const [consentFilter, setConsentFilter] = useState<"all" | "yes" | "no">("all");
  const [query, setQuery] = useState("");

  const teams = useMemo(() => {
    const counts = new Map<string, number>();
    for (const e of employees) {
      const t = parseTeam(e.role);
      if (t) counts.set(t, (counts.get(t) ?? 0) + 1);
    }
    return Array.from(counts.entries()).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  }, [employees]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return employees.filter((e) => {
      if (teamFilter !== "all" && parseTeam(e.role) !== teamFilter) return false;
      if (consentFilter === "yes" && !e.consent) return false;
      if (consentFilter === "no" && e.consent) return false;
      if (q) {
        const hay = `${e.name} ${e.role ?? ""} ${e.phone}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [consentFilter, employees, query, teamFilter]);

  return (
    <div className="stack-lg">
      <div className="filter-bar">
        <div className="filter-pills">
          <button
            type="button"
            className={`filter-pill${teamFilter === "all" && consentFilter === "all" ? " active" : ""}`}
            onClick={() => {
              setTeamFilter("all");
              setConsentFilter("all");
            }}
          >
            All ({employees.length})
          </button>
          {teams.map(([name, count]) => (
            <button
              key={name}
              type="button"
              className={`filter-pill${teamFilter === name ? " active" : ""}`}
              onClick={() => setTeamFilter(teamFilter === name ? "all" : name)}
            >
              {name} ({count})
            </button>
          ))}
        </div>

        <input
          type="search"
          className="filter-search"
          value={query}
          onChange={(ev) => setQuery(ev.target.value)}
          placeholder={`Filter ${employees.length} engineers…`}
          aria-label="Filter engineers"
        />
      </div>

      <section className="panel">
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Name</th>
                <th>Role</th>
                <th>Phone</th>
                <th>Consent</th>
                <th>Window (IST)</th>
                <th>Call</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((e) => (
                <tr key={e.id}>
                  <td style={{ fontWeight: 600 }}>{e.name}</td>
                  <td>{e.role ?? ""}</td>
                  <td className="mono">{e.phone}</td>
                  <td>
                    <span className={`sticker${e.consent ? " mint" : " sun"}`}>
                      {e.consent ? "yes" : "no"}
                    </span>
                  </td>
                  <td className="mono">
                    {e.calling_window_start}–{e.calling_window_end}
                  </td>
                  <td>
                    <CallButton employeeId={e.id} disabled={!e.consent} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
