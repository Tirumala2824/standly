export type ViridisStep = 0 | 1 | 2 | 3 | 4;

export type ViridisLegendItem = {
  step: ViridisStep;
  label: string;
};

export const DEFAULT_VIRIDIS_STEPS: readonly ViridisLegendItem[] = [
  { step: 0, label: "Low 0" },
  { step: 1, label: "1–2" },
  { step: 2, label: "3–4" },
  { step: 3, label: "5–6" },
  { step: 4, label: "High 7+" },
] as const;

export function viridisStepForCount(
  count: number,
  thresholds: readonly [number, number, number, number] = [1, 3, 5, 7],
): ViridisStep {
  if (count <= 0) return 0;
  if (count < thresholds[1]) return 1;
  if (count < thresholds[2]) return 2;
  if (count < thresholds[3]) return 3;
  return 4;
}

export default function ViridisLegend({
  label = "Density scale",
  steps = DEFAULT_VIRIDIS_STEPS,
  compact = false,
}: {
  label?: string;
  steps?: readonly ViridisLegendItem[];
  compact?: boolean;
}) {
  return (
    <div
      className={compact ? "viridis-legend viridis-legend--compact" : "viridis-legend"}
      role="group"
      aria-label={label}
    >
      <span className="viridis-legend-title">{label}</span>
      <ul className="viridis-legend-list">
        {steps.map((item) => (
          <li key={item.step} className="viridis-legend-item">
            <span className="viridis-swatch" data-step={item.step} aria-hidden="true" />
            <span className="viridis-legend-label">{item.label}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}
