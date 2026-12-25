import type { DemoStatus } from "@/lib/types";
import ResetDemoButton from "./ResetDemoButton";

function clockLabel(iso: string): string {
  const d = new Date(iso);
  return d.toLocaleString("en-IN", {
    timeZone: "Asia/Kolkata",
    weekday: "short",
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** Always visible: whether calls on this screen are real Bolna calls or simulations. */
export default function ModeBanner({ status, canReset }: { status: DemoStatus | null; canReset: boolean }) {
  if (!status) return null;
  if (status.is_demo) {
    return (
      <div className="mode-banner no-print" data-mode="demo" role="note">
        <span>
          <span className="mode-pill">DEMO</span>{" "}
          <strong>Seeded, synthetic team.</strong> Calls are simulated through the real webhook pipeline; no phone is dialled.
          {status.clock_pinned ? <> Clock pinned to <strong>{clockLabel(status.clock)} IST</strong>.</> : null}
        </span>
        {canReset ? <ResetDemoButton /> : null}
      </div>
    );
  }
  return (
    <div className="mode-banner no-print" data-mode={status.bolna_live ? "live" : "dry"} role="note">
      <span>
        <span className="mode-pill">{status.bolna_live ? "LIVE" : "DRY RUN"}</span>{" "}
        {status.bolna_live ? (
          <>Calls are placed through <strong>Bolna</strong> to consented engineers inside their calling window.</>
        ) : (
          <>No Bolna key configured: calls are recorded as <strong>dry runs</strong> and never dialled.</>
        )}
      </span>
    </div>
  );
}
