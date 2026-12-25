"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { errorText, postJSON } from "@/lib/api";
import type { PermissionDef, ResolvedRole } from "@/lib/rbac";
import { RoleTag } from "./Tags";

export default function RoleManager({
  roles,
  permissionsCatalog,
}: {
  roles: ResolvedRole[];
  permissionsCatalog: PermissionDef[];
}) {
  const router = useRouter();
  const [id, setId] = useState("");
  const [label, setLabel] = useState("");
  const [group, setGroup] = useState("custom");
  const [tier, setTier] = useState(50);
  const [scope, setScope] = useState<"all" | "team" | "self">("team");
  const [selectedPerms, setSelectedPerms] = useState<string[]>(["dashboard:view", "brief:read"]);
  const [visibleRoles, setVisibleRoles] = useState<string[]>(["team"]);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const [busy, setBusy] = useState(false);

  function toggleItem(list: string[], value: string, setter: (v: string[]) => void) {
    setter(list.includes(value) ? list.filter((x) => x !== value) : [...list, value]);
  }

  async function onCreate(ev: React.FormEvent) {
    ev.preventDefault();
    setMsg(null);
    setBusy(true);
    try {
      const res = await postJSON<{ role?: { id: string } }>("/api/rbac/roles", {
        id,
        label,
        group,
        tier: Number(tier),
        scope,
        permissions: selectedPerms,
        visibleRoleIds: visibleRoles,
      });
      if (!res.ok) {
        setMsg({ kind: "err", text: errorText(res.data, "Could not create the role") });
        return;
      }
      const roleId = "role" in res.data ? res.data.role?.id : id;
      setMsg({ kind: "ok", text: `Added role ${roleId}` });
      setId("");
      setLabel("");
      router.refresh();
    } catch {
      setMsg({ kind: "err", text: "Could not create the role" });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="stack-lg">
      <section className="panel">
        <h2>Add a role</h2>
        <p className="panel-note">Active as soon as it is saved, no deploy needed</p>
        <form className="stack-lg" onSubmit={(ev) => void onCreate(ev)}>
          <div className="form-grid">
            <label className="field-label">
              Role id
              <input value={id} onChange={(e) => setId(e.target.value)} required />
            </label>
            <label className="field-label">
              Display label
              <input value={label} onChange={(e) => setLabel(e.target.value)} required />
            </label>
            <label className="field-label">
              Group
              <input value={group} onChange={(e) => setGroup(e.target.value)} required />
            </label>
            <label className="field-label">
              Tier
              <input type="number" value={tier} onChange={(e) => setTier(Number(e.target.value))} required />
            </label>
            <label className="field-label">
              Data scope
              <select value={scope} onChange={(e) => setScope(e.target.value as "all" | "team" | "self")}>
                <option value="all">Everyone</option>
                <option value="team">Their team</option>
                <option value="self">Only themselves</option>
              </select>
            </label>
          </div>

          <div>
            <div className="field-group-label">
              Permissions <span className="mono">{selectedPerms.length}</span>
            </div>
            <div className="filter-pills">
              {permissionsCatalog.map((p) => (
                <button
                  key={p.key}
                  type="button"
                  className={`filter-pill${selectedPerms.includes(p.key) ? " active" : ""}`}
                  onClick={() => toggleItem(selectedPerms, p.key, setSelectedPerms)}
                >
                  <span className="mono">{p.key}</span>
                </button>
              ))}
            </div>
          </div>

          <div>
            <div className="field-group-label">
              Can see <span className="mono">{visibleRoles.join(", ") || "none"}</span>
            </div>
            <div className="filter-pills">
              <button
                type="button"
                className={`filter-pill${visibleRoles.includes("*") ? " active" : ""}`}
                onClick={() => setVisibleRoles(visibleRoles.includes("*") ? [] : ["*"])}
              >
                All roles
              </button>
              {roles.map((r) => (
                <button
                  key={r.id}
                  type="button"
                  className={`filter-pill${visibleRoles.includes(r.id) ? " active" : ""}`}
                  onClick={() => toggleItem(visibleRoles.filter((v) => v !== "*"), r.id, setVisibleRoles)}
                >
                  {r.label}
                </button>
              ))}
            </div>
          </div>

          <div className="form-actions">
            <button type="submit" className="btn-ink" disabled={busy}>
              {busy ? "Saving…" : "Create role"}
            </button>
            {msg && <span className={`msg ${msg.kind}`}>{msg.text}</span>}
          </div>
        </form>
      </section>

      <section className="panel">
        <h2>
          Roles and permissions <span className="mono">{roles.length}</span>
        </h2>
        <div className="table-scroll" tabIndex={0} role="region" aria-label="Roles and permissions">
          <table>
            <thead>
              <tr>
                <th>Role</th>
                <th>Group</th>
                <th className="num">Tier</th>
                <th>Scope</th>
                <th>Inherits</th>
                <th>Visible roles</th>
                <th>Effective permissions</th>
              </tr>
            </thead>
            <tbody>
              {roles.map((r) => (
                <tr key={r.id}>
                  <td>
                    <RoleTag label={r.label} tone={r.tone} />
                  </td>
                  <td>{r.group}</td>
                  <td className="mono num">{r.tier}</td>
                  <td className="mono">{r.scope}</td>
                  <td className="mono">{r.inherits.join(", ") || "none"}</td>
                  <td className="mono">{r.effectiveVisibleRoleIds.join(", ")}</td>
                  <td className="mono">
                    {r.effectivePermissions.length} · {r.effectivePermissions.join(", ")}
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
