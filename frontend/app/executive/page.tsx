import AccessRestricted from "@/components/AccessRestricted";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { buildAuthorizedDirectory, hasPermission, loadPolicy } from "@/lib/rbac";
import type { DailyReport, Employee, UpdateRow } from "@/lib/types";
import Link from "next/link";

export const dynamic = "force-dynamic";

export default async function ExecutivePage() {
  const session = requireSession("/executive");
  if (!hasPermission(session.role, "executive:view")) {
    return (
      <AccessRestricted
        roleLabel={session.role.label}
        missingPermission="executive:view"
        resource="Executive Overview"
      />
    );
  }

  const policy = loadPolicy();
  const [employees, updates] = await Promise.all([
    getJSON<Employee[]>("/api/employees"),
    getJSON<UpdateRow[]>("/api/updates"),
  ]);

  const latestDate = updates.reduce<string>((m, u) => (!m || u.update_date > m ? u.update_date : m), "");
  const report = await getJSON<DailyReport>(`/api/reports/daily?date=${encodeURIComponent(latestDate)}`);
  const dir = buildAuthorizedDirectory(
    policy,
    { name: session.name, team: session.team, roleId: session.roleId },
    employees
  );

  const missingRoles = dir.roleCoverage.filter((r) => !r.visible);
  const highBlockers = report.insights.filter((i) => i.severity === "high");

  return (
    <div className="stack-lg">
      <header className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">{session.role.label} view</span>
          <span className="sticker">{dir.visibleUsers.length}/{dir.totalUsersInSource} users visible</span>
          <span className="sticker">{dir.roleCoverage.filter((r) => r.visible).length}/{dir.roleCoverage.length} roles visible</span>
          {missingRoles.length === 0 ? (
            <span className="sticker mint">all defined roles covered</span>
          ) : (
            <span className="sticker coral">{missingRoles.length} missing</span>
          )}
        </div>
        <h1>Executive overview</h1>
        <p>
          Full visibility across every defined role — Executive, Leadership, and Team — combined with live blocker pressure on {latestDate}.
        </p>
      </header>

      <section className="panel">
        <h2>Role visibility coverage ({dir.roleCoverage.length} defined roles)</h2>
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Role</th>
                <th>Group</th>
                <th>Tier</th>
                <th>Visible / Total</th>
                <th>Status</th>
              </tr>
            </thead>
            <tbody>
              {dir.roleCoverage.map((r) => (
                <tr key={r.roleId}>
                  <td>
                    <span className="sticker" style={{ background: r.roleTone }}>
                      {r.roleLabel}
                    </span>
                  </td>
                  <td className="mono">{r.roleGroup}</td>
                  <td className="mono">{r.roleTier}</td>
                  <td className="mono">
                    {r.visibleCount} / {r.totalCount}
                  </td>
                  <td>
                    {r.visible ? (
                      <span className="sticker mint">visible</span>
                    ) : (
                      <span className="sticker coral">{r.reason}</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      <section className="panel">
        <h2>High-priority items ({highBlockers.length} on {latestDate})</h2>
        <div className="brief-grid">
          {highBlockers.slice(0, 6).map((item, idx) => (
            <article key={`${item.id}-${idx}`} className="brief-card">
              <div className="brief-card-top">
                <span className="sticker coral">{item.severity}</span>
                <span className="sticker">{item.kind.replace(/_/g, " ")}</span>
              </div>
              <h3 className="brief-card-title">
                <Link href={`/items/${item.id}?date=${encodeURIComponent(latestDate)}`}>{item.title}</Link>
              </h3>
              <p className="brief-card-quote">“{item.evidence[0]?.quote ?? item.body}”</p>
            </article>
          ))}
        </div>
      </section>

      <section className="panel">
        <h2>All visible leaders &amp; contributors ({dir.visibleUsers.length})</h2>
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Name</th>
                <th>Role</th>
                <th>Team</th>
                <th>Title</th>
                <th>Source</th>
              </tr>
            </thead>
            <tbody>
              {dir.visibleUsers.map((u) => (
                <tr key={u.id}>
                  <td style={{ fontWeight: 600 }}>{u.name}</td>
                  <td>
                    <span className="sticker" style={{ background: u.roleTone }}>
                      {u.roleLabel}
                    </span>
                  </td>
                  <td>{u.team}</td>
                  <td>{u.title}</td>
                  <td className="mono">{u.source}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
