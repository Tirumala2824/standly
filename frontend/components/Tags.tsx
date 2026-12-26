import type { CSSProperties, ReactNode } from "react";
import VizTooltip from "@/components/VizTooltip";

export type Tone = "neg" | "warn" | "pos" | "quiet" | "none";

/** Quiet text tag. Colour only ever comes from a small dot that carries meaning. */
export function Tag({
  tone = "none",
  children,
  tooltip,
}: {
  tone?: Tone;
  children: ReactNode;
  tooltip?: ReactNode;
}) {
  if (tooltip) {
    return (
      <VizTooltip content={tooltip} focusable>
        <span className="tag" data-tone={tone}>
          {children}
        </span>
      </VizTooltip>
    );
  }
  return (
    <span className="tag" data-tone={tone}>
      {children}
    </span>
  );
}

/** Role label with the role's own colour as a dot, never as a fill. */
export function RoleTag({ label, tone }: { label: string; tone: string }) {
  return (
    <span className="tag" data-tone="role" style={{ "--tone": tone } as CSSProperties}>
      {label}
    </span>
  );
}

export function severityTone(severity: string): Tone {
  if (severity === "high") return "neg";
  if (severity === "medium") return "warn";
  return "quiet";
}

const CALL_WARN = new Set(["queued", "initiated", "ringing", "in-progress", "in_progress", "rescheduled", "no_response"]);

/** Completed and cancelled calls stay neutral so failed/pending ones stand out. */
export function callTone(status: string): Tone {
  if (status === "completed" || status === "cancelled") return "quiet";
  if (CALL_WARN.has(status)) return "warn";
  return "neg";
}

export function commitmentTone(status: string): Tone {
  if (status === "delayed") return "neg";
  return "quiet";
}
