import type { InsightState } from "./types";

export const STATE_LABEL: Record<InsightState, string> = {
  open: "Needs review",
  accepted: "Accepted",
  deferred: "Not now",
  dismissed: "Dismissed",
  resolved: "Resolved",
  clarification_requested: "Asked on next call",
};

export const SOURCE_LABEL: Record<string, string> = {
  live: "Live · Bolna",
  simulated: "Simulated",
  seed: "Seeded history",
};
