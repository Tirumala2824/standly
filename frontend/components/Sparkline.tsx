import { describeTrend, normalizeDatedPoints, type DatedPoint } from "@/lib/series";

export type SparklineTone = "ink" | "neg" | "warn" | "pos";
export type SparklineVariant = "line" | "bars";

export type SparklineProps = {
  points: readonly DatedPoint[];
  label: string;
  unit?: string;
  formatValue?: (value: number) => string;
  tone?: SparklineTone;
  variant?: SparklineVariant;
  width?: number;
  height?: number;
  showSpan?: boolean;
  decorative?: boolean;
  className?: string;
};

export default function Sparkline({
  points,
  label,
  unit,
  formatValue,
  tone = "ink",
  variant = "line",
  width = 44,
  height = 18,
  showSpan = false,
  decorative = false,
  className,
}: SparklineProps) {
  const normalized = normalizeDatedPoints(points);
  if (normalized.length < 2) return null;

  const values = normalized.map((p) => p.value);
  const min = Math.min(...values);
  const max = Math.max(...values);
  const range = max - min;

  const ariaLabel = decorative ? undefined : describeTrend(normalized, label, { unit, formatValue });

  const renderGraphic = () => {
    if (variant === "bars") {
      const padX = 1;
      const padY = 2;
      const innerW = Math.max(1, width - padX * 2);
      const innerH = Math.max(1, height - padY * 2);
      const gap = 2;
      const n = normalized.length;
      const barW = Math.max(2, (innerW - gap * (n - 1)) / n);
      const baselineY = height - padY;

      return normalized.map((pt, idx) => {
        const x = Number((padX + idx * (barW + gap)).toFixed(2));
        let barH: number;
        if (max <= 0) {
          barH = 2;
        } else if (range === 0) {
          barH = Math.max(3, innerH * 0.65);
        } else {
          barH = Math.max(3, (pt.value / max) * innerH);
        }
        const y = Number((baselineY - barH).toFixed(2));
        return (
          <rect
            key={pt.date}
            x={x}
            y={y}
            width={Number(barW.toFixed(2))}
            height={Number(barH.toFixed(2))}
            rx={1}
            fill="currentColor"
          />
        );
      });
    }

    const padX = 3;
    const padY = 3;
    const innerW = Math.max(1, width - padX * 2);
    const innerH = Math.max(1, height - padY * 2);
    const stepX = innerW / (normalized.length - 1);

    const coords = normalized.map((pt, idx) => {
      const x = Number((padX + idx * stepX).toFixed(2));
      const y =
        range === 0
          ? Number((height / 2).toFixed(2))
          : Number((padY + innerH - ((pt.value - min) / range) * innerH).toFixed(2));
      return { x, y };
    });

    const polylinePoints = coords.map((c) => `${c.x},${c.y}`).join(" ");
    const last = coords[coords.length - 1];

    return (
      <>
        <polyline
          fill="none"
          stroke="currentColor"
          strokeWidth={1.6}
          strokeLinecap="round"
          strokeLinejoin="round"
          points={polylinePoints}
        />
        <circle cx={last.x} cy={last.y} r={2.2} fill="currentColor" />
      </>
    );
  };

  return (
    <span
      className={className ? `sparkline ${className}` : "sparkline"}
      data-tone={tone}
      data-variant={variant}
    >
      <svg
        className="sparkline-svg"
        width={width}
        height={height}
        viewBox={`0 0 ${width} ${height}`}
        fill="none"
        role={decorative ? undefined : "img"}
        aria-label={ariaLabel}
        aria-hidden={decorative ? "true" : undefined}
        focusable="false"
      >
        {renderGraphic()}
      </svg>
      {showSpan ? (
        <span className="sparkline-span" aria-hidden="true">
          {normalized.length}d
        </span>
      ) : null}
    </span>
  );
}
