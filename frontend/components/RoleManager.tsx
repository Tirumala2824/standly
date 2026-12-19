"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import type { PermissionDef, ResolvedRole } from "@/lib/rbac";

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
      const res = await fetch("/api/rbac/roles", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          id,
          label,
          group,
          tier: Number(tier),
          scope,
          permissions: selectedPerms,
          visibleRoleIds: visibleRoles,
        }),
      });
      const data = (await res.json().catch(() => ({}))) as { detail?: string; role?: { id: string } };
      if (!res.ok) {
        setMsg({ kind: "err", text: data.detail ?? "Could not create role" });
        return;
      }
      setMsg({ kind: "ok", text: `Added role "${data.role?.id}" to policy store` });
      setId("");
      setLabel("");
      router.refresh();
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="stack-lg">
      <section className="panel">
        <h2>Add dynamic role</h2>
        <p style={{ margin: "0 0 14px", fontSize: 13.5, color: "var(--muted)" }}>
          Writes straight into the runtime policy configuration — immediately active without code changes.
        </p>
        <form className="stack-lg" onSubmit={(ev) => void onCreate(ev)}>
          <div className="form-grid">
            <label className="field-label">
              Role ID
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
              <select
                value={scope}
                onChange={(e) => setScope(e.target.value as "all" | "team" | "self")}
                style={{
                  fontFamily: "var(--f-body)",
                  fontSize: 14,
                  padding: "9px 11px",
                  borderRadius: "var(--radius-sm)",
                  border: "1.5px solid var(--ink)",
                  background: "var(--bg)",
                }}
              >
                <option value="all">all</option>
                <option value="team">team</option>
                <option value="self">self</option>
              </select>
            </label>
          </div>

          <div>
            <div className="mono" style={{ fontSize: 11, fontWeight: 700, marginBottom: 6 }}>
              PERMISSIONS ({selectedPerms.length})
            </div>
            <div className="filter-pills">
              {permissionsCatalog.map((p) => (
                <button
                  key={p.key}
                  type="button"
                  className={`filter-pill${selectedPerms.includes(p.key) ? " active" : ""}`}
                  onClick={() => toggleItem(selectedPerms, p.key, setSelectedPerms)}
                >
                  {p.key}
                </button>
              ))}
            </div>
          </div>

          <div>
            <div className="mono" style={{ fontSize: 11, fontWeight: 700, marginBottom: 6 }}>
              VISIBLE ROLES ({visibleRoles.join(", ") || "none"})
            </div>
            <div className="filter-pills">
              <button
                type="button"
                className={`filter-pill${visibleRoles.includes("*") ? " active" : ""}`}
                onClick={() => setVisibleRoles(visibleRoles.includes("*") ? [] : ["*"])}
              >
                * (all roles)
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

          <div style={{ display: "flex", alignItems: "center", gap: 12, flexWrap: "wrap" }}>
            <button type="submit" className="btn-ink" disabled={busy}>
              {busy ? "Saving…" : "Create role"}
            </button>
            {msg && <span className={`msg ${msg.kind}`} style={{ marginTop: 0 }}>{msg.text}</span>}
          </div>
        </form>
      </section>

      <section className="panel">
        <h2>Role &amp; permission matrix ({roles.length})</h2>
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Role</th>
                <th>Group</th>
                <th>Tier</th>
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
                    <span className="sticker" style={{ background: r.tone }}>
                      {r.label}
                    </span>
                  </td>
                  <td className="mono">{r.group}</td>
                  <td className="mono">{r.tier}</td>
                  <td className="mono">{r.scope}</td>
                  <td className="mono">{r.inherits.join(", ") || "none"}</td>
                  <td className="mono">{r.effectiveVisibleRoleIds.join(", ")}</td>
                  <td className="mono" style={{ fontSize: 11 }}>{r.effectivePermissions.length}: {r.effectivePermissions.join(", ")}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
