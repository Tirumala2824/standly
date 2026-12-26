"use client";

import { useRouter } from "next/navigation";
import { Fragment, useId, useMemo, useState } from "react";
import { errorText, patchJSON } from "@/lib/api";
import CallButton from "./CallButton";
import DataTableContainer, { type DataTableColumn } from "./DataTableContainer";
import FilterPillGroup from "./FilterPillGroup";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";
import { RoleTag } from "./Tags";
import type { DirectoryUser, HiddenRoleReport, RoleCoverageItem } from "@/lib/rbac";

type EditDraft = {
  name: string;
  phone: string;
  role: string;
  consent: boolean;
  start: string;
  end: string;
};

function parseCallingWindow(callingWindow?: string): { start: string; end: string } {
  const raw = (callingWindow ?? "").trim();
  if (!raw) return { start: "10:00", end: "18:00" };
  const parts = raw.split(/[–-]/).map((p) => p.trim());
  return {
    start: parts[0] || "10:00",
    end: parts[1] || "18:00",
  };
}

export default function TeamRoster({
  users,
  roleCoverage,
  hiddenRoles,
  canInitiateCall,
  canManageTeam = false,
}: {
  users: DirectoryUser[];
  roleCoverage: RoleCoverageItem[];
  hiddenRoles: HiddenRoleReport[];
  canInitiateCall: boolean;
  canManageTeam?: boolean;
}) {
  const router = useRouter();
  const statusId = useId();
  const [roleFilter, setRoleFilter] = useState("all");
  const [teamFilter, setTeamFilter] = useState("all");
  const [query, setQuery] = useState("");
  const [editingUserId, setEditingUserId] = useState<string | null>(null);
  const [draft, setDraft] = useState<EditDraft>({
    name: "",
    phone: "",
    role: "",
    consent: false,
    start: "10:00",
    end: "18:00",
  });
  const [saving, setSaving] = useState(false);
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);

  function openEdit(u: DirectoryUser) {
    if (!u.backendEmployeeId) return;
    if (editingUserId === u.id) {
      setEditingUserId(null);
      return;
    }
    const win = parseCallingWindow(u.callingWindow);
    setEditingUserId(u.id);
    setDraft({
      name: u.name,
      phone: u.phone ?? "",
      role: u.title ?? "",
      consent: Boolean(u.consent),
      start: win.start,
      end: win.end,
    });
    setMsg(null);
  }

  async function onSaveEdit(ev: React.FormEvent, u: DirectoryUser) {
    ev.preventDefault();
    if (!u.backendEmployeeId) return;
    const trimmedName = draft.name.trim();
    const trimmedPhone = draft.phone.trim();
    if (!trimmedName) {
      setMsg({ kind: "err", text: "Name is required" });
      return;
    }
    if (!trimmedPhone) {
      setMsg({ kind: "err", text: "Phone is required" });
      return;
    }

    setSaving(true);
    setMsg(null);
    try {
      const res = await patchJSON(`/api/employees/${u.backendEmployeeId}`, {
        name: trimmedName,
        phone: trimmedPhone,
        role: draft.role.trim(),
        consent: draft.consent,
        calling_window_start: draft.start || "10:00",
        calling_window_end: draft.end || "18:00",
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not update employee") });
        return;
      }
      setEditingUserId(null);
      setMsg({ kind: "ok", text: `Updated ${trimmedName}.` });
      router.refresh();
    } finally {
      setSaving(false);
    }
  }

  const rosterColumns: DataTableColumn[] = [
    { label: "Name" },
    { label: "Role" },
    { label: "Team" },
    { label: "Title" },
    { label: "Source" },
    { label: "Consent and window" },
    ...(canInitiateCall ? [{ label: "Call" }] : []),
    ...(canManageTeam ? [{ label: "Edit" }] : []),
  ];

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
        <StatusMessage id={statusId} message={msg} />
        <DataTableContainer label="Team roster" columns={rosterColumns}>
          {filtered.map((u) => {
            const isEditing = canManageTeam && editingUserId === u.id && Boolean(u.backendEmployeeId);
            return (
              <Fragment key={u.id}>
                <tr>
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
                  {canManageTeam && (
                    <td>
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm"
                        disabled={!u.backendEmployeeId || saving}
                        aria-expanded={isEditing}
                        title={u.backendEmployeeId ? undefined : "Directory-only rows cannot be edited"}
                        onClick={() => openEdit(u)}
                      >
                        {isEditing ? "Close" : "Edit"}
                      </button>
                    </td>
                  )}
                </tr>
                {isEditing ? (
                  <tr>
                    <td colSpan={rosterColumns.length}>
                      <form
                        className="form-grid"
                        aria-label={`Edit ${u.name}`}
                        onSubmit={(ev) => void onSaveEdit(ev, u)}
                      >
                        <label className="field-label">
                          Name
                          <input
                            name="name"
                            required
                            value={draft.name}
                            onChange={(ev) => setDraft((prev) => ({ ...prev, name: ev.target.value }))}
                          />
                        </label>
                        <label className="field-label">
                          Phone
                          <input
                            name="phone"
                            type="tel"
                            required
                            value={draft.phone}
                            onChange={(ev) => setDraft((prev) => ({ ...prev, phone: ev.target.value }))}
                          />
                        </label>
                        <label className="field-label">
                          Role
                          <input
                            name="role"
                            value={draft.role}
                            onChange={(ev) => setDraft((prev) => ({ ...prev, role: ev.target.value }))}
                          />
                        </label>
                        <label className="field-label">
                          Window start
                          <input
                            name="start"
                            type="time"
                            value={draft.start}
                            onChange={(ev) => setDraft((prev) => ({ ...prev, start: ev.target.value }))}
                          />
                        </label>
                        <label className="field-label">
                          Window end
                          <input
                            name="end"
                            type="time"
                            value={draft.end}
                            onChange={(ev) => setDraft((prev) => ({ ...prev, end: ev.target.value }))}
                          />
                        </label>
                        <label className="check-row">
                          <input
                            name="consent"
                            type="checkbox"
                            checked={draft.consent}
                            onChange={(ev) => setDraft((prev) => ({ ...prev, consent: ev.target.checked }))}
                          />{" "}
                          Consent to calls
                        </label>
                        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                          <button type="submit" className="btn-ink" disabled={saving}>
                            {saving ? "Saving…" : "Save changes"}
                          </button>
                          <button
                            type="button"
                            className="btn btn-ghost"
                            disabled={saving}
                            onClick={() => setEditingUserId(null)}
                          >
                            Cancel
                          </button>
                        </div>
                      </form>
                    </td>
                  </tr>
                ) : null}
              </Fragment>
            );
          })}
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
