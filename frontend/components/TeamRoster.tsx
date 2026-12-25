"use client";

import { useMemo, useState } from "react";
import CallButton from "./CallButton";
import { RoleTag } from "./Tags";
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
            All roles <span className="filter-count">{users.length}</span>
          </button>
          {visibleRoleTabs.map((r) => (
            <button
              key={r.roleId}
              type="button"
              className={`filter-pill${roleFilter === r.roleId ? " active" : ""}`}
              onClick={() => setRoleFilter(roleFilter === r.roleId ? "all" : r.roleId)}
            >
              <span className="role-dot" style={{ background: r.roleTone }} aria-hidden="true" />
              {r.roleLabel} <span className="filter-count">{r.visibleCount}</span>
            </button>
          ))}
        </div>

        <input
          type="search"
          className="filter-search"
          value={query}
          onChange={(ev) => setQuery(ev.target.value)}
          placeholder="Search people"
          aria-label="Search people"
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
              {name} <span className="filter-count">{count}</span>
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
                <th>Consent and window</th>
                {canInitiateCall && <th>Call</th>}
              </tr>
            </thead>
            <tbody>
              {filtered.map((u) => (
                <tr key={u.id}>
                  <td>
                    <div className="cell-name">{u.name}</div>
                    {u.email ? <div className="cell-sub">{u.email}</div> : null}
                  </td>
                  <td>
                    <RoleTag label={u.roleLabel} tone={u.roleTone} />
                  </td>
                  <td>{u.team}</td>
                  <td>{u.title}</td>
                  <td className="mono">{u.source}</td>
                  <td className="mono">
                    {u.backendEmployeeId
                      ? `${u.consent ? "Yes" : "No"} · ${u.callingWindow ?? ""}`
                      : "Directory only"}
                  </td>
                  {canInitiateCall && (
                    <td>
                      {u.backendEmployeeId ? (
                        <CallButton employeeId={u.backendEmployeeId} employeeName={u.name} disabled={!u.consent} />
                      ) : (
                        <span className="cell-muted">Not callable</span>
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
        <section className="panel panel-muted" aria-label="Hidden roles and reasons">
          <h2>
            Hidden roles <span className="mono">{hiddenRoles.length}</span>
          </h2>
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th>Role</th>
                  <th>Group</th>
                  <th className="num">Hidden</th>
                  <th>Reason</th>
                </tr>
              </thead>
              <tbody>
                {hiddenRoles.map((hr) => (
                  <tr key={hr.roleId}>
                    <td className="cell-name">{hr.roleLabel}</td>
                    <td>{hr.roleGroup}</td>
                    <td className="mono num">{hr.count}</td>
                    <td>{hr.reason}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}
    </div>
  );
}
