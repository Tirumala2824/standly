"use client";

import { useMemo, useState } from "react";
import BatchCallControl from "./BatchCallControl";
import CallButton from "./CallButton";
import DataTableContainer from "./DataTableContainer";
import FilterPillGroup from "./FilterPillGroup";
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

  const isFiltered = roleFilter !== "all" || teamFilter !== "all" || query.trim().length > 0;

  const callableIdsInView = useMemo(
    () =>
      filtered
        .filter((u): u is DirectoryUser & { backendEmployeeId: number } => typeof u.backendEmployeeId === "number")
        .map((u) => u.backendEmployeeId),
    [filtered]
  );

  const directoryOnlyInView = useMemo(
    () =>
      filtered
        .filter((u) => typeof u.backendEmployeeId !== "number")
        .map((u) => ({
          id: u.id,
          name: u.name,
          team: u.team || undefined,
          reason: "Directory only — not callable",
        })),
    [filtered]
  );

  return (
    <div className="stack-lg">
      {/* Dynamic Role Coverage Pills — EVERY permitted role appears, zero hardcoded filters */}
      <div className="filter-bar">
        <FilterPillGroup
          label="Filter by role"
          items={[
            {
              id: "all",
              label: "All roles",
              count: users.length,
              pressed: roleFilter === "all" && teamFilter === "all",
              onToggle: () => {
                setRoleFilter("all");
                setTeamFilter("all");
              },
            },
            ...visibleRoleTabs.map((r) => ({
              id: r.roleId,
              label: r.roleLabel,
              count: r.visibleCount,
              leading: <span className="role-dot" style={{ background: r.roleTone }} aria-hidden="true" />,
              pressed: roleFilter === r.roleId,
              onToggle: () => setRoleFilter(roleFilter === r.roleId ? "all" : r.roleId),
            })),
          ]}
        />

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
        <FilterPillGroup
          label="Filter by team"
          items={teams.map(([name, count]) => ({
            id: name,
            label: name,
            count,
            pressed: teamFilter === name,
            onToggle: () => setTeamFilter(teamFilter === name ? "all" : name),
          }))}
        />
      )}

      <section className="panel">
        {canInitiateCall && filtered.length > 0 ? (
          <div className="batch-roster-bar">
            <BatchCallControl
              label={isFiltered ? "Call eligible in view" : "Call all eligible"}
              employeeIds={callableIdsInView}
              directoryOnlySkipped={directoryOnlyInView}
              summaryText={
                isFiltered
                  ? `Scoped to ${filtered.length} filtered ${filtered.length === 1 ? "person" : "people"}`
                  : `${filtered.length} visible ${filtered.length === 1 ? "person" : "people"} in roster`
              }
            />
          </div>
        ) : null}
        <DataTableContainer
          label="Team roster"
          columns={[
            { label: "Name" },
            { label: "Role" },
            { label: "Team" },
            { label: "Title" },
            { label: "Source" },
            { label: "Consent and window" },
            ...(canInitiateCall ? [{ label: "Call" }] : []),
          ]}
        >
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
        </DataTableContainer>
      </section>

      {/* Explicit hidden-role explanations — never silent omission */}
      {hiddenRoles.length > 0 && (
        <section className="panel panel-muted" aria-label="Hidden roles and reasons">
          <h2 id="hidden-roles-h">
            Hidden roles <span className="mono">{hiddenRoles.length}</span>
          </h2>
          <DataTableContainer
            labelledBy="hidden-roles-h"
            columns={[
              { label: "Role" },
              { label: "Group" },
              { label: "Hidden", className: "num" },
              { label: "Reason" },
            ]}
          >
            {hiddenRoles.map((hr) => (
              <tr key={hr.roleId}>
                <td className="cell-name">{hr.roleLabel}</td>
                <td>{hr.roleGroup}</td>
                <td className="mono num">{hr.count}</td>
                <td>{hr.reason}</td>
              </tr>
            ))}
          </DataTableContainer>
        </section>
      )}
    </div>
  );
}
