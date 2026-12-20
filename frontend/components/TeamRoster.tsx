"use client";

import { useMemo, useState } from "react";
import CallButton from "./CallButton";
import type { DirectoryUser, HiddenRoleReport, RoleCoverageItem } from "@/lib/rbac";

export default function TeamRoster({
  users,
  roleCoverage,
  hiddenRoles,
  canInitiateCall,
}: {
  users: DirectoryUser[];
  roleCoverage: RoleCoverageItem[];
  hiddenRoles: HiddenRoleReport[];
  canInitiateCall: boolean;
}) {
  const [roleFilter, setRoleFilter] = useState("all");
  const [teamFilter, setTeamFilter] = useState("all");
  const [query, setQuery] = useState("");

  const visibleRoleTabs = useMemo(
    () => roleCoverage.filter((r) => r.visibleCount > 0),
    [roleCoverage]
  );

  const teams = useMemo(() => {
    const counts = new Map<string, number>();
    for (const u of users) {
      if (u.team) counts.set(u.team, (counts.get(u.team) ?? 0) + 1);
    }
    return Array.from(counts.entries()).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  }, [users]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return users.filter((u) => {
      if (roleFilter !== "all" && u.roleId !== roleFilter) return false;
      if (teamFilter !== "all" && u.team !== teamFilter) return false;
      if (q) {
        const hay = `${u.name} ${u.title} ${u.team} ${u.roleLabel} ${u.email ?? ""} ${u.phone ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [query, roleFilter, teamFilter, users]);

  return (
    <div className="stack-lg">
      {/* Dynamic Role Coverage Pills — EVERY permitted role appears, zero hardcoded filters */}
      <div className="filter-bar">
        <div className="filter-pills">
          <button
            type="button"
            className={`filter-pill${roleFilter === "all" && teamFilter === "all" ? " active" : ""}`}
            onClick={() => {
              setRoleFilter("all");
              setTeamFilter("all");
            }}
          >
            All roles ({users.length})
          </button>
          {visibleRoleTabs.map((r) => (
            <button
              key={r.roleId}
              type="button"
              className={`filter-pill${roleFilter === r.roleId ? " active" : ""}`}
              onClick={() => setRoleFilter(roleFilter === r.roleId ? "all" : r.roleId)}
              style={roleFilter === r.roleId ? undefined : { background: r.roleTone }}
            >
              {r.roleLabel} ({r.visibleCount})
            </button>
          ))}
        </div>

        <input
          type="search"
          className="filter-search"
          value={query}
          onChange={(ev) => setQuery(ev.target.value)}
          placeholder={`Search ${users.length} users…`}
          aria-label="Search visible users"
        />
      </div>

      {teams.length > 1 && (
        <div className="filter-pills">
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
      )}

      <section className="panel">
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Name</th>
                <th>Role</th>
                <th>Team</th>
                <th>Title</th>
                <th>Source</th>
                <th>Consent / Window</th>
                {canInitiateCall && <th>Call</th>}
              </tr>
            </thead>
            <tbody>
              {filtered.map((u) => (
                <tr key={u.id}>
                  <td style={{ fontWeight: 600 }}>
                    {u.name}
                    {u.email ? (
                      <div className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                        {u.email}
                      </div>
                    ) : null}
                  </td>
                  <td>
                    <span className="sticker" style={{ background: u.roleTone }}>
                      {u.roleLabel}
                    </span>
                  </td>
                  <td>{u.team}</td>
                  <td>{u.title}</td>
                  <td className="mono" style={{ fontSize: 11 }}>{u.source}</td>
                  <td className="mono" style={{ fontSize: 11.5 }}>
                    {u.backendEmployeeId
                      ? `${u.consent ? "yes" : "no"} · ${u.callingWindow ?? ""}`
                      : "directory"}
                  </td>
                  {canInitiateCall && (
                    <td>
                      {u.backendEmployeeId ? (
                        <CallButton employeeId={u.backendEmployeeId} disabled={!u.consent} />
                      ) : (
                        <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>n/a</span>
                      )}
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      {/* Explicit hidden-role explanations — never silent omission */}
      {hiddenRoles.length > 0 && (
        <section className="panel" style={{ background: "var(--tint)" }} aria-label="Hidden roles and reasons">
          <h2>Hidden roles ({hiddenRoles.length})</h2>
          <div className="evidence-list">
            {hiddenRoles.map((hr) => (
              <div key={hr.roleId} className="evidence-card">
                <div className="context-tags">
                  <span className="sticker coral">{hr.roleLabel}</span>
                  <span className="sticker">{hr.count} hidden</span>
                  <span className="sticker">{hr.roleGroup}</span>
                </div>
                <p style={{ margin: 0, fontSize: 13.5 }}>{hr.reason}</p>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
