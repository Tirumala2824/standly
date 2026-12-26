import { Tag } from "@/components/Tags";

export type LoadingSkeletonVariant = "overview" | "table" | "split" | "detail" | "ask";

export type LoadingSkeletonProps = {
  /** Layout preset matched to the target Verdo carbon desk screen. */
  variant?: LoadingSkeletonVariant;
  /** Accessible name for the status region. Defaults to "Loading". */
  label?: string;
  /** Visible heading describing the view being loaded. */
  heading?: string;
  /** Supporting line describing the ledger data being prepared. */
  description?: string;
  /** Number of KPI cells to render for overview/table headers. */
  kpiCount?: number;
  /** Number of placeholder rows to render in table/list skeletons. */
  rowCount?: number;
  /** Number of columns in table skeletons. */
  columnCount?: number;
};

export default function LoadingSkeleton({
  variant = "overview",
  label = "Loading",
  heading = "Loading Verdo carbon desk…",
  description = "Preparing ledger figures, batch records, and verification state.",
  kpiCount = 6,
  rowCount = 5,
  columnCount = 5,
}: LoadingSkeletonProps) {
  const showKpis = variant === "overview" || variant === "table";
  const kpis = Array.from({ length: kpiCount }, (_, i) => i);
  const rows = Array.from({ length: rowCount }, (_, i) => i);
  const cols = Array.from({ length: columnCount }, (_, i) => i);

  return (
    <section
      className="verdo-skeleton-shell"
      role="status"
      aria-live="polite"
      aria-atomic="true"
      aria-busy="true"
      aria-label={label}
    >
      <div className="verdo-skeleton-head">
        <div className="context-tags">
          <Tag tone="quiet">Loading</Tag>
        </div>
        <h1>{heading}</h1>
        <p className="verdo-skeleton-desc">{description}</p>
      </div>

      {showKpis ? (
        <div className="kpi-strip verdo-skeleton-kpis" aria-hidden="true">
          {kpis.map((idx) => (
            <div key={idx} className="kpi">
              <span className="verdo-skel-bar verdo-skel-bar--sm" />
              <span className="verdo-skel-bar verdo-skel-bar--lg" />
              <span className="verdo-skel-bar verdo-skel-bar--md" />
            </div>
          ))}
        </div>
      ) : null}

      {variant === "ask" ? (
        <div className="hero-grid" aria-hidden="true">
          <div className="panel verdo-skeleton-panel">
            <span className="verdo-skel-bar verdo-skel-bar--sm" />
            <span className="verdo-skel-bar verdo-skel-bar--title" />
            <span className="verdo-skel-bar verdo-skel-bar--wide" />
            <span className="verdo-skel-bar verdo-skel-bar--md" />
          </div>
          <div className="panel verdo-skeleton-panel">
            <span className="verdo-skel-bar verdo-skel-bar--sm" />
            <span className="verdo-skel-bar verdo-skel-bar--block" />
          </div>
        </div>
      ) : null}

      {variant === "detail" ? (
        <div className="call-split" aria-hidden="true">
          <div className="panel verdo-skeleton-panel">
            <span className="verdo-skel-bar verdo-skel-bar--sm" />
            <span className="verdo-skel-bar verdo-skel-bar--wide" />
            <span className="verdo-skel-bar verdo-skel-bar--wide" />
            <span className="verdo-skel-bar verdo-skel-bar--md" />
          </div>
          <div className="panel verdo-skeleton-panel">
            <span className="verdo-skel-bar verdo-skel-bar--sm" />
            <span className="verdo-skel-bar verdo-skel-bar--md" />
            <span className="verdo-skel-bar verdo-skel-bar--wide" />
          </div>
        </div>
      ) : null}

      {variant === "split" ? (
        <div className="dash-grid" aria-hidden="true">
          <div className="panel verdo-skeleton-panel">
            {rows.slice(0, 4).map((row) => (
              <div key={row} className="verdo-skeleton-row">
                <span className="verdo-skel-bar verdo-skel-bar--md" />
                <span className="verdo-skel-bar verdo-skel-bar--wide" />
              </div>
            ))}
          </div>
          <div className="panel verdo-skeleton-panel">
            {rows.slice(0, 3).map((row) => (
              <div key={row} className="verdo-skeleton-row">
                <span className="verdo-skel-bar verdo-skel-bar--sm" />
                <span className="verdo-skel-bar verdo-skel-bar--wide" />
              </div>
            ))}
          </div>
        </div>
      ) : null}

      {variant === "overview" || variant === "table" ? (
        <div className="panel verdo-skeleton-panel" aria-hidden="true">
          <div className="verdo-skeleton-table-head">
            {cols.map((col) => (
              <span key={col} className="verdo-skel-bar verdo-skel-bar--sm" />
            ))}
          </div>
          <div className="verdo-skeleton-table-body">
            {rows.map((row) => (
              <div key={row} className="verdo-skeleton-table-row">
                {cols.map((col) => (
                  <span
                    key={col}
                    className={
                      col === 0
                        ? "verdo-skel-bar verdo-skel-bar--md"
                        : "verdo-skel-bar verdo-skel-bar--cell"
                    }
                  />
                ))}
              </div>
            ))}
          </div>
        </div>
      ) : null}
    </section>
  );
}
