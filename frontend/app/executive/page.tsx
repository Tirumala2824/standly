import type { Metadata } from "next";
import Link from "next/link";
import AccessRestricted from "@/components/AccessRestricted";
import DataTableContainer from "@/components/DataTableContainer";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type DirectoryResponse } from "@/lib/rbac";
import type { DailyReport, MetaSummary } from "@/lib/types";
import { RoleTag, Tag, severityTone } from "@/components/Tags";
import ViridisLegend from "@/components/ViridisLegend";
import { capitalize, cleanTitle, formatLabel, formatShortDate, humanizeDates } from "@/lib/brief";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Executive Overview",
};

export default async function ExecutivePage() {
  const { session, cookieHeader } = await requireSession("/executive");
  if (!hasPermission(session.permissions, "executive:view")) {
    return (
      <AccessRestricted
        roleLabel={session.roleLabel}
        missingPermission="executive:view"
        resource="Executive Overview"
      />
    );
  }

  const [dir, meta] = await Promise.all([
    getJSON<DirectoryResponse>("/api/auth/directory", cookieHeader),
    getJSON<MetaSummary>("/api/meta/summary", cookieHeader),
  ]);

  const latestDate = meta.latest_update_date ?? "";
  const report = await getJSON<DailyReport>(
    latestDate ? `/api/reports/daily?date=${encodeURIComponent(latestDate)}` : "/api/reports/daily",
    cookieHeader
  );

  const missingRoles = dir.roleCoverage.filter((r) => !r.visible);
  const highBlockers = report.insights.filter((i) => i.severity === "high");

  const effectiveDate = latestDate || report.date;
  const dateLabel = formatShortDate(effectiveDate);

  return (
    <div className="stack-lg">
      <header className="hero-panel">
        <div className="page-meta">
          <span>
            <span className="mono">{dir.visibleUsers.length}</span> of <span className="mono">{dir.totalUsersInSource}</span> people visible
          </span>
          <span>
            <span className="mono">{dir.roleCoverage.filter((r) => r.visible).length}</span> of{" "}
            <span className="mono">{dir.roleCoverage.length}</span> roles visible
          </span>
          {missingRoles.length === 0 ? (
            <Tag tone="pos">All roles covered</Tag>
          ) : (
            <Tag tone="neg">{missingRoles.length} roles missing</Tag>
          )}
        </div>
        <h1>Executive overview</h1>
        <p>
          Who can see what across {dir.roleCoverage.length} roles, and the high-priority items for {dateLabel}
        </p>
      </header>

      <div className="analytics-surface">
      <ViridisLegend
        label="Priority & coverage density"
        steps={[
          { step: 0, label: "Low 0" },
          { step: 1, label: "1–2" },
          { step: 2, label: "3–4" },
          { step: 3, label: "5–6" },
          { step: 4, label: "High 7+" },
        ]}
      />
      <section className="panel">
        <h2 id="role-coverage-h">
          Role coverage <span className="mono">{dir.roleCoverage.length}</span>
        </h2>
        <DataTableContainer
          labelledBy="role-coverage-h"
          columns={[
            { label: "Role" },
            { label: "Group" },
            { label: "Tier", className: "num" },
            { label: "Visible", className: "num" },
            { label: "Status" },
          ]}
        >
          {dir.roleCoverage.map((r) => (
            <tr key={r.roleId}>
              <td>
                <RoleTag label={r.roleLabel} tone={r.roleTone} />
              </td>
              <td>{formatLabel(r.roleGroup)}</td>
              <td className="mono num">{r.roleTier}</td>
              <td className="mono num">
                {r.visibleCount} of {r.totalCount}
              </td>
              <td>
                {r.visible ? <Tag tone="quiet">Visible</Tag> : <Tag tone="neg">{r.reason}</Tag>}
              </td>
            </tr>
          ))}
        </DataTableContainer>
      </section>

      <section className="panel">
        <h2>
          High-priority items on {dateLabel} <span className="mono">{highBlockers.length}</span>
        </h2>
        {highBlockers.length === 0 ? (
          <div className="empty-box">No high-priority items on {dateLabel}</div>
        ) : (
          <div className="brief-grid">
            {highBlockers.slice(0, 6).map((item, idx) => (
              <article key={`${item.id}-${idx}`} className="brief-card">
                <div className="brief-card-main">
                  <div className="brief-card-top">
                    <Tag tone={severityTone(item.severity)}>{capitalize(item.severity)}</Tag>
                    <span>{formatLabel(item.kind)}</span>
                  </div>
                  <h3 className="brief-card-title">
                    <Link href={`/items/${item.id}?date=${encodeURIComponent(effectiveDate)}`}>{cleanTitle(item.title)}</Link>
                  </h3>
                  <p className="brief-card-quote">
                    <span>{item.evidence[0]?.quote ? `“${item.evidence[0].quote}”` : humanizeDates(item.body)}</span>
                  </p>
                </div>
              </article>
            ))}
          </div>
        )}
      </section>

      <section className="panel">
        <h2 id="visible-users-h">
          Everyone you can see <span className="mono">{dir.visibleUsers.length}</span>
        </h2>
        <DataTableContainer
          labelledBy="visible-users-h"
          columns={[
            { label: "Name" },
            { label: "Role" },
            { label: "Team" },
            { label: "Title" },
            { label: "Source" },
          ]}
        >
          {dir.visibleUsers.map((u) => (
            <tr key={u.id}>
              <td className="cell-name">{u.name}</td>
              <td>
                <RoleTag label={u.roleLabel} tone={u.roleTone} />
              </td>
              <td>{u.team}</td>
              <td>{u.title}</td>
              <td className="mono">{u.source}</td>
            </tr>
          ))}
        </DataTableContainer>
      </section>
      </div>
    </div>
  );
}
