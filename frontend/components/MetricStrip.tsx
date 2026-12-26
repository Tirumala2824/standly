import Link from "next/link";
import type { CSSProperties } from "react";

export type MetricTone = "pos" | "warn" | "neg";

export type MetricBarSegment = {
  width: string;
  color: string;
};

export type MetricTile = {
  id?: string;
  label: string;
  value: string | number;
  unit?: string;
  note?: string;
  tone?: MetricTone;
  statusLabel?: string;
  segments?: MetricBarSegment[];
  href?: string;
};

export type MetricStripProps = {
  label: string;
  items: MetricTile[];
  columns?: number;
};

const DEFAULT_STATUS_LABEL: Record<MetricTone, string> = {
  neg: "Action",
  warn: "Watch",
  pos: "OK",
};

function StatusGlyph({ tone }: { tone: MetricTone }) {
  if (tone === "neg") {
    return (
      <svg className="kpi-status-icon" viewBox="0 0 8 8" width="8" height="8" aria-hidden="true" focusable="false">
        <polygon points="4,0.75 7.5,7 0.5,7" fill="currentColor" />
      </svg>
    );
  }
  if (tone === "warn") {
    return (
      <svg className="kpi-status-icon" viewBox="0 0 8 8" width="8" height="8" aria-hidden="true" focusable="false">
        <polygon points="4,0.5 7.5,4 4,7.5 0.5,4" fill="currentColor" />
      </svg>
    );
  }
  return (
    <svg className="kpi-status-icon" viewBox="0 0 8 8" width="8" height="8" aria-hidden="true" focusable="false">
      <circle cx="4" cy="4" r="3" fill="currentColor" />
    </svg>
  );
}

function MetricTileBody({ item }: { item: MetricTile }) {
  const statusText = item.tone ? (item.statusLabel ?? DEFAULT_STATUS_LABEL[item.tone]) : null;
  return (
    <>
      <span className="kpi-head">
        <span className="kpi-label">{item.label}</span>
        {item.tone && statusText ? (
          <span className="kpi-status" data-tone={item.tone}>
            <StatusGlyph tone={item.tone} />
            <span>{statusText}</span>
          </span>
        ) : null}
      </span>
      <span className="kpi-value">
        {item.value}
        {item.unit ? <small>{item.unit}</small> : null}
      </span>
      {item.segments && item.segments.length > 0 ? (
        <span className="kpi-bar" aria-hidden="true">
          {item.segments.map((seg, idx) => (
            <span key={idx} style={{ width: seg.width, background: seg.color }} />
          ))}
        </span>
      ) : null}
      {item.note ? <span className="kpi-note">{item.note}</span> : null}
    </>
  );
}

export default function MetricStrip({ label, items, columns }: MetricStripProps) {
  const cols = columns ?? items.length;
  return (
    <section
      className="kpi-strip"
      aria-label={label}
      data-cols={cols}
      style={{ "--kpi-cols": cols } as CSSProperties}
    >
      {items.map((item, idx) => {
        const key = item.id ?? `${item.label}-${idx}`;
        if (item.href) {
          if (item.href.startsWith("#")) {
            return (
              <a key={key} href={item.href} className="kpi kpi-link" data-tone={item.tone}>
                <MetricTileBody item={item} />
              </a>
            );
          }
          return (
            <Link key={key} href={item.href} className="kpi kpi-link" data-tone={item.tone}>
              <MetricTileBody item={item} />
            </Link>
          );
        }
        return (
          <div key={key} className="kpi" data-tone={item.tone}>
            <MetricTileBody item={item} />
          </div>
        );
      })}
    </section>
  );
}
