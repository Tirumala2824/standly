import type { Metadata } from "next";
import Link from "next/link";
import AccessRestricted from "@/components/AccessRestricted";
import DataTableContainer from "@/components/DataTableContainer";
import TimeRangeToggle from "@/components/TimeRangeToggle";
import { getJSON, getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission, type DirectoryResponse } from "@/lib/rbac";
import { TIME_RANGE_LABELS, isIsoDate, parseTimeRange } from "@/lib/server";
import type { DailyReport, HeatmapResponse, MetaSummary } from "@/lib/types";
import { RoleTag, Tag, severityTone } from "@/components/Tags";
import { capitalize, cleanTitle, formatLabel, formatShortDate, humanizeDates } from "@/lib/brief";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Executive Overview",
};

export default async function ExecutivePage({
  searchParams,
}: {
  searchParams: Promise<{ range?: string; date?: string; team?: string }>;
}) {
  const sp = await searchParams;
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

  const range = parseTimeRange(sp.range, "today");
  const team = sp.team?.trim() || "";

  const [dir, meta] = await Promise.all([
    getJSON<DirectoryResponse>("/api/auth/directory", cookieHeader),
    getJSON<MetaSummary>("/api/meta/summary", cookieHeader),
  ]);

  const latestDate = isIsoDate(sp.date) ? sp.date : (meta.latest_update_date ?? "");
  const reportQs = [
    latestDate ? `date=${encodeURIComponent(latestDate)}` : "",
    team ? `team=${encodeURIComponent(team)}` : "",
  ]
    .filter(Boolean)
    .join("&");

  const report = await getJSON<DailyReport>(
    reportQs ? `/api/reports/daily?${reportQs}` : "/api/reports/daily",
    cookieHeader
  );

  const effectiveDate = latestDate || report.date;
  const heatmapQ = `range=${encodeURIComponent(range)}&as_of=${encodeURIComponent(effectiveDate)}&metric=updates${team ? `&team=${encodeURIComponent(team)}` : ""}`;
  const heatmap = await getJSONOr<HeatmapResponse | null>(
    `/api/analytics/heatmap?${heatmapQ}`,
    cookieHeader,
    null
  );

  const missingRoles = dir.roleCoverage.filter((r) => !r.visible);
  const highBlockers = report.insights.filter((i) => i.severity === "high");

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
        <div className="head-controls no-print" style={{ marginTop: 12 }}>
          <TimeRangeToggle
            basePath="/executive"
            activeRange={range}
            preserveParams={{ date: sp.date, team: team || undefined }}
            inline
          />
        </div>
      </header>

      {heatmap && (range !== "today" || heatmap.provenance_notice) ? (
        <div className="callout-dashed" role="status">
          <strong>{TIME_RANGE_LABELS[range]} overview</strong> ({formatShortDate(heatmap.start_date)} – {formatShortDate(heatmap.end_date)}):{" "}
          <span className="mono">{heatmap.total_count}</span> updates · provenance{" "}
          <span className="mono">{heatmap.data_provenance}</span> · granularity{" "}
          <span className="mono">{heatmap.granularity}</span>.
          {heatmap.provenance_notice ? ` ${heatmap.provenance_notice}` : ""}
        </div>
      ) : null}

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
  );
}
