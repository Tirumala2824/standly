"use client";

import { useMemo, useState } from "react";
import CallButton from "./CallButton";
import FilterPillGroup from "./FilterPillGroup";
import SortableTable, { type SortableColumn } from "./SortableTable";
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
        <SortableTable
          label="Team roster"
          rows={filtered}
          rowKey={(u) => u.id}
          columns={[
            {
              key: "name",
              label: "Name",
              sortType: "text",
              sortValue: (u) => u.name,
              render: (u) => (
                <>
                  <div className="cell-name">{u.name}</div>
                  {u.email ? <div className="cell-sub">{u.email}</div> : null}
                </>
              ),
            },
            {
              key: "role",
              label: "Role",
              cellClassName: "cell-nowrap",
              sortType: "text",
              sortValue: (u) => u.roleLabel,
              render: (u) => <RoleTag label={u.roleLabel} tone={u.roleTone} />,
            },
            {
              key: "team",
              label: "Team",
              sortType: "text",
              sortValue: (u) => u.team,
              render: (u) => u.team,
            },
            {
              key: "title",
              label: "Title",
              sortType: "text",
              sortValue: (u) => u.title,
              render: (u) => u.title,
            },
            {
              key: "source",
              label: "Source",
              className: "mono",
              sortType: "text",
              sortValue: (u) => u.source,
              render: (u) => u.source,
            },
            {
              key: "consent",
              label: "Consent and window",
              className: "mono",
              sortType: "text",
              sortValue: (u) =>
                u.backendEmployeeId
                  ? `${u.consent ? "Yes" : "No"} · ${u.callingWindow ?? ""}`
                  : "Directory only",
              render: (u) =>
                u.backendEmployeeId
                  ? `${u.consent ? "Yes" : "No"} · ${u.callingWindow ?? ""}`
                  : "Directory only",
            },
            ...(canInitiateCall
              ? [
                  {
                    key: "call",
                    label: "Call",
                    className: "cell-actions",
                    sortable: false,
                    render: (u: DirectoryUser) =>
                      u.backendEmployeeId ? (
                        <CallButton employeeId={u.backendEmployeeId} employeeName={u.name} disabled={!u.consent} />
                      ) : (
                        <span className="cell-muted">Not callable</span>
                      ),
                  } satisfies SortableColumn<DirectoryUser>,
                ]
              : []),
          ]}
        />
      </section>

      {/* Explicit hidden-role explanations — never silent omission */}
      {hiddenRoles.length > 0 && (
        <section className="panel panel-muted" aria-label="Hidden roles and reasons">
          <h2 id="hidden-roles-h">
            Hidden roles <span className="mono">{hiddenRoles.length}</span>
          </h2>
          <SortableTable
            labelledBy="hidden-roles-h"
            rows={hiddenRoles}
            rowKey={(hr) => hr.roleId}
            columns={[
              {
                key: "role",
                label: "Role",
                cellClassName: "cell-name cell-nowrap",
                sortType: "text",
                sortValue: (hr) => hr.roleLabel,
                render: (hr) => hr.roleLabel,
              },
              {
                key: "group",
                label: "Group",
                sortType: "text",
                sortValue: (hr) => hr.roleGroup,
                render: (hr) => hr.roleGroup,
              },
              {
                key: "count",
                label: "Hidden",
                className: "num mono",
                sortType: "number",
                sortValue: (hr) => hr.count,
                defaultDirection: "descending",
                render: (hr) => hr.count,
              },
              {
                key: "reason",
                label: "Reason",
                sortType: "text",
                sortValue: (hr) => hr.reason,
                render: (hr) => hr.reason,
              },
            ]}
          />
        </section>
      )}
    </div>
  );
}
