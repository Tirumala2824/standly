"use client";

import { useRouter } from "next/navigation";
import { useId, useState } from "react";
import { errorText, postJSON } from "@/lib/api";
import type { PermissionDef, ResolvedRole } from "@/lib/rbac";
import FilterPillGroup from "./FilterPillGroup";
import SortableTable from "./SortableTable";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";
import { RoleTag } from "./Tags";

type RoleField = "id" | "label" | "group" | "tier" | "scope";

function inferRoleErrorFields(text: string): Set<RoleField> {
  const lower = text.toLowerCase();
  const fields = new Set<RoleField>();
  if (lower.includes("id") || lower.includes("role")) fields.add("id");
  if (lower.includes("label")) fields.add("label");
  if (lower.includes("group")) fields.add("group");
  if (lower.includes("tier")) fields.add("tier");
  if (lower.includes("scope")) fields.add("scope");
  if (fields.size === 0) {
    fields.add("id");
    fields.add("label");
  }
  return fields;
}

export default function RoleManager({
  roles,
  permissionsCatalog,
}: {
  roles: ResolvedRole[];
  permissionsCatalog: PermissionDef[];
}) {
  const router = useRouter();
  const statusId = useId();
  const [id, setId] = useState("");
  const [label, setLabel] = useState("");
  const [group, setGroup] = useState("custom");
  const [tier, setTier] = useState(50);
  const [scope, setScope] = useState<"all" | "team" | "self">("team");
  const [selectedPerms, setSelectedPerms] = useState<string[]>(["dashboard:view", "brief:read"]);
  const [visibleRoles, setVisibleRoles] = useState<string[]>(["team"]);
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);
  const [invalidFields, setInvalidFields] = useState<Set<RoleField>>(() => new Set());
  const [busy, setBusy] = useState(false);

  function clearFieldError(field: RoleField) {
    setInvalidFields((prev) => {
      if (!prev.has(field)) return prev;
      const next = new Set(prev);
      next.delete(field);
      return next;
    });
  }

  function toggleItem(list: string[], value: string, setter: (v: string[]) => void) {
    setter(list.includes(value) ? list.filter((x) => x !== value) : [...list, value]);
  }

  async function onCreate(ev: React.FormEvent) {
    ev.preventDefault();
    if (!id.trim()) {
      setInvalidFields(new Set(["id"]));
      setMsg({ kind: "err", text: "Role id is required" });
      return;
    }
    if (!label.trim()) {
      setInvalidFields(new Set(["label"]));
      setMsg({ kind: "err", text: "Display label is required" });
      return;
    }
    if (!group.trim()) {
      setInvalidFields(new Set(["group"]));
      setMsg({ kind: "err", text: "Group is required" });
      return;
    }
    setInvalidFields(new Set());
    setMsg(null);
    setBusy(true);
    try {
      const res = await postJSON<{ role?: { id: string } }>("/api/rbac/roles", {
        id: id.trim(),
        label: label.trim(),
        group: group.trim(),
        tier: Number(tier),
        scope,
        permissions: selectedPerms,
        visibleRoleIds: visibleRoles,
      });
      if (!res.ok) {
        const err = errorText(res.data, "Could not create the role");
        setInvalidFields(inferRoleErrorFields(err));
        setMsg({ kind: "err", text: err });
        return;
      }
      const roleId = "role" in res.data ? res.data.role?.id : id.trim();
      setMsg({ kind: "ok", text: `Added role ${roleId}` });
      setId("");
      setLabel("");
      router.refresh();
    } catch {
      setInvalidFields(new Set(["id", "label"]));
      setMsg({ kind: "err", text: "Could not create the role" });
    } finally {
      setBusy(false);
    }
  }

  const fieldErrorProps = (field: RoleField) =>
    invalidFields.has(field)
      ? { "aria-invalid": true as const, "aria-describedby": statusId }
      : {};

  return (
    <div className="stack-lg">
      <section className="panel">
        <h2>Add a role</h2>
        <p className="panel-note">Active as soon as it is saved, no deploy needed</p>
        <form className="stack-lg" onSubmit={(ev) => void onCreate(ev)}>
          <div className="form-grid">
            <label className="field-label">
              Role id
              <input
                value={id}
                onChange={(e) => {
                  setId(e.target.value);
                  clearFieldError("id");
                }}
                required
                {...fieldErrorProps("id")}
              />
            </label>
            <label className="field-label">
              Display label
              <input
                value={label}
                onChange={(e) => {
                  setLabel(e.target.value);
                  clearFieldError("label");
                }}
                required
                {...fieldErrorProps("label")}
              />
            </label>
            <label className="field-label">
              Group
              <input
                value={group}
                onChange={(e) => {
                  setGroup(e.target.value);
                  clearFieldError("group");
                }}
                required
                {...fieldErrorProps("group")}
              />
            </label>
            <label className="field-label">
              Tier
              <input
                type="number"
                value={tier}
                onChange={(e) => {
                  setTier(Number(e.target.value));
                  clearFieldError("tier");
                }}
                required
                {...fieldErrorProps("tier")}
              />
            </label>
            <label className="field-label">
              Data scope
              <select
                value={scope}
                onChange={(e) => {
                  setScope(e.target.value as "all" | "team" | "self");
                  clearFieldError("scope");
                }}
                {...fieldErrorProps("scope")}
              >
                <option value="all">Everyone</option>
                <option value="team">Their team</option>
                <option value="self">Only themselves</option>
              </select>
            </label>
          </div>

          <FilterPillGroup
            as="fieldset"
            legend={
              <>
                Permissions <span className="mono">{selectedPerms.length}</span>
              </>
            }
            items={permissionsCatalog.map((p) => ({
              id: p.key,
              label: <span className="mono">{p.key}</span>,
              pressed: selectedPerms.includes(p.key),
              onToggle: () => toggleItem(selectedPerms, p.key, setSelectedPerms),
            }))}
          />

          <FilterPillGroup
            as="fieldset"
            legend={
              <>
                Can see <span className="mono">{visibleRoles.join(", ") || "none"}</span>
              </>
            }
            items={[
              {
                id: "*",
                label: "All roles",
                pressed: visibleRoles.includes("*"),
                onToggle: () => setVisibleRoles(visibleRoles.includes("*") ? [] : ["*"]),
              },
              ...roles.map((r) => ({
                id: r.id,
                label: r.label,
                pressed: visibleRoles.includes(r.id),
                onToggle: () => toggleItem(visibleRoles.filter((v) => v !== "*"), r.id, setVisibleRoles),
              })),
            ]}
          />

          <div className="form-actions">
            <button type="submit" className="btn-ink" disabled={busy}>
              {busy ? "Saving…" : "Create role"}
            </button>
            <StatusMessage id={statusId} as="span" message={msg} />
          </div>
        </form>
      </section>

      <section className="panel">
        <h2 id="roles-permissions-h">
          Roles and permissions <span className="mono">{roles.length}</span>
        </h2>
        <SortableTable
          labelledBy="roles-permissions-h"
          rows={roles}
          rowKey={(r) => r.id}
          columns={[
            {
              key: "role",
              label: "Role",
              cellClassName: "cell-nowrap",
              sortType: "text",
              sortValue: (r) => r.label,
              render: (r) => <RoleTag label={r.label} tone={r.tone} />,
            },
            {
              key: "group",
              label: "Group",
              sortType: "text",
              sortValue: (r) => r.group,
              render: (r) => r.group,
            },
            {
              key: "tier",
              label: "Tier",
              className: "num mono",
              sortType: "number",
              sortValue: (r) => r.tier,
              render: (r) => r.tier,
            },
            {
              key: "scope",
              label: "Scope",
              className: "mono",
              sortType: "text",
              sortValue: (r) => r.scope,
              render: (r) => r.scope,
            },
            {
              key: "inherits",
              label: "Inherits",
              className: "mono",
              sortType: "text",
              sortValue: (r) => r.inherits.join(", ") || "none",
              render: (r) => r.inherits.join(", ") || "none",
            },
            {
              key: "visible",
              label: "Visible roles",
              className: "mono",
              sortType: "text",
              sortValue: (r) => r.effectiveVisibleRoleIds.join(", "),
              render: (r) => r.effectiveVisibleRoleIds.join(", "),
            },
            {
              key: "permissions",
              label: "Effective permissions",
              className: "mono",
              sortType: "number",
              sortValue: (r) => r.effectivePermissions.length,
              defaultDirection: "descending",
              render: (r) => `${r.effectivePermissions.length} · ${r.effectivePermissions.join(", ")}`,
            },
          ]}
        />
      </section>
    </div>
  );
}
