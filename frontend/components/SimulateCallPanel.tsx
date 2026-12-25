"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import type { DemoScenario, SimulationResult } from "@/lib/types";

let pendingRefreshResult: SimulationResult | null = null;

/**
 * Demo mode only. Runs a scripted, clearly labelled illustrative transcript through the real pipeline:
 * guards -> signed webhooks (call-disconnected, completed, redelivery) -> extraction -> commitments.
 */
export default function SimulateCallPanel({
  scenarios,
  employeeIds,
}: {
  scenarios: DemoScenario[];
  employeeIds: Record<string, number>;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [scenarioId, setScenarioId] = useState(scenarios[0]?.id ?? "");
  const [result, setResult] = useState<SimulationResult | null>(() => {
    const restored = pendingRefreshResult;
    pendingRefreshResult = null;
    return restored;
  });
  const [error, setError] = useState<string | null>(null);
  const scenario = scenarios.find((s) => s.id === scenarioId);

  const run = () =>
    start(async () => {
      setError(null);
      setResult(null);
      pendingRefreshResult = null;
      const employeeId = scenario ? employeeIds[scenario.employee] : undefined;
      if (!scenario || !employeeId) {
        setError("This scenario's engineer is not visible to your role.");
        return;
      }
      const res = await postJSON<SimulationResult>("/api/demo/simulate-call", { employee_id: employeeId, scenario_id: scenario.id });
      if (!res.ok) {
        setError(errorText(res.data, "Simulation failed"));
        return;
      }
      const nextResult = res.data as SimulationResult;
      pendingRefreshResult = nextResult;
      setResult(nextResult);
      router.refresh();
    });

  if (scenarios.length === 0) return null;

  return (
    <div>
      <label className="field-label">
        Illustrative call script
        <select className="team-select" value={scenarioId} onChange={(e) => setScenarioId(e.target.value)} disabled={pending}>
          {scenarios.map((s) => (
            <option key={s.id} value={s.id}>
              {s.title}
            </option>
          ))}
        </select>
      </label>
      {scenario ? <span className="explain">Shows: {scenario.shows.join(" · ")}. Scripted text, not a recording.</span> : null}
      <div className="side-actions">
        <button type="button" className="btn-ink btn-sm" disabled={pending} onClick={run}>
          {pending ? "Running pipeline…" : "Simulate call"}
        </button>
      </div>
      {error && <div className="msg err" role="alert">{error}</div>}
      {result && (
        <div role="status">
          <ol className="trace">
            {result.trace.map((t, i) => (
              <li key={i}>
                <span>
                  <strong>{t.step === "webhook" ? `Webhook · ${t.status}` : "Call placed (simulated)"}</strong>
                  {t.result ? <> → <code>{t.result}</code></> : null}
                  <span className="explain" style={{ marginTop: 0 }}>{t.detail}</span>
                </span>
              </li>
            ))}
          </ol>
          {result.update ? (
            <p className="explain">
              Extracted update #{result.update.id} ({result.update.extraction_method}):{" "}
              {result.update.blockers.length} blocker{result.update.blockers.length === 1 ? "" : "s"},{" "}
              {result.update.dependencies.length} dependenc{result.update.dependencies.length === 1 ? "y" : "ies"}.{" "}
              <Link href={`/calls/${result.call_id}`}>Open the conversation →</Link>
            </p>
          ) : (
            <p className="explain">No one spoke, so no update was created. <Link href={`/calls/${result.call_id}`}>Open the call →</Link></p>
          )}
        </div>
      )}
    </div>
  );
}
