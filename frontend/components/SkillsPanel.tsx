"use client";

import { useState } from "react";
import { errorText, postJSON } from "@/lib/api";
import type { SkillMetadata, SkillRunResult } from "@/lib/types";
import { Tag } from "./Tags";

const DEFAULT_SAMPLE_INPUTS: Record<string, string> = {
  "standup-extraction": JSON.stringify(
    {
      transcript: "Yesterday I finished the auth migration. Today I am wiring up the billing tests. Blocked on Vikram for staging API keys.",
      employee_name: "Divya Rao",
    },
    null,
    2,
  ),
  "daily-brief-synthesis": JSON.stringify(
    {
      report_date: "2026-04-20",
      employees_count: 6,
      updates: [
        { employee_name: "Divya Rao", today_plan: "Ship checkout validation", blockers: ["Waiting on staging keys"] },
      ],
      dependencies: [],
      blockers: [],
      delayed_commitments: [],
    },
    null,
    2,
  ),
};

export default function SkillsPanel({ skills, aiReachable }: { skills: SkillMetadata[]; aiReachable: boolean }) {
  const defaultSkill = skills.find((s) => s.id === "standup-extraction") ?? skills[0];
  const [selectedId, setSelectedId] = useState(defaultSkill?.id ?? "standup-extraction");
  const [inputJson, setInputJson] = useState(
    DEFAULT_SAMPLE_INPUTS[defaultSkill?.id ?? "standup-extraction"] ?? "{}",
  );
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<SkillRunResult | null>(null);
  const [err, setErr] = useState<string | null>(null);

  function onSelect(id: string) {
    setSelectedId(id);
    setInputJson(DEFAULT_SAMPLE_INPUTS[id] ?? "{}");
    setResult(null);
    setErr(null);
  }

  async function onRun(ev: React.FormEvent) {
    ev.preventDefault();
    setRunning(true);
    setErr(null);
    setResult(null);
    try {
      let parsed: Record<string, unknown>;
      try {
        parsed = JSON.parse(inputJson) as Record<string, unknown>;
      } catch {
        setErr("Input must be valid JSON.");
        return;
      }
      const res = await postJSON<SkillRunResult>(`/api/skills/${encodeURIComponent(selectedId)}/run`, {
        input: parsed,
      });
      if (!res.ok) {
        setErr(errorText(res.data, "Skill execution failed"));
        return;
      }
      setResult(res.data as SkillRunResult);
    } finally {
      setRunning(false);
    }
  }

  return (
    <section className="panel">
      <div className="panel-head">
        <h2>AI skills runtime</h2>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <span className="count">{skills.length} skills</span>
          {aiReachable ? <Tag tone="pos">AI service online</Tag> : <Tag tone="neg">AI service offline</Tag>}
        </div>
      </div>
      <p className="panel-note">
        Modular intelligence skills running in the Python AI microservice (<span className="mono">ai-service</span>),
        orchestrated by the Rust API over an authenticated internal channel.
      </p>

      {skills.length === 0 ? (
        <div className="empty-box">
          No skills returned. Ensure <span className="mono">ai-service</span> is running on{" "}
          <span className="mono">STANDLY_AI_SERVICE_URL</span>.
        </div>
      ) : (
        <div className="stack-lg">
          <ul className="side-list">
            {skills.map((s) => (
              <li key={s.id}>
                <div className="side-row">
                  <div>
                    <span className="side-title">
                      {s.name} <Tag tone="quiet">{s.id}</Tag> <Tag tone="quiet">v{s.version}</Tag>{" "}
                      <Tag tone="quiet">{s.category}</Tag>{" "}
                      {s.enabled === false ? <Tag tone="neg">Disabled</Tag> : <Tag tone="pos">Active</Tag>}
                    </span>
                    <span className="side-sub">{s.description}</span>
                  </div>
                  <button
                    type="button"
                    className={selectedId === s.id ? "btn-ink" : "btn-ghost"}
                    onClick={() => onSelect(s.id)}
                  >
                    {selectedId === s.id ? "Selected" : "Inspect"}
                  </button>
                </div>
              </li>
            ))}
          </ul>

          <form className="stack-lg" onSubmit={(ev) => void onRun(ev)}>
            <label className="field-label">
              Run skill <span className="mono">{selectedId}</span> (JSON input)
              <textarea
                rows={6}
                className="mono"
                value={inputJson}
                onChange={(e) => setInputJson(e.target.value)}
              />
            </label>
            <div>
              <button type="submit" className="btn-ink" disabled={running || !aiReachable}>
                {running ? "Running skill…" : `Run ${selectedId}`}
              </button>
            </div>
          </form>

          {err ? <div className="callout-warn">{err}</div> : null}
          {result ? (
            <div className="callout-dashed">
              <div style={{ marginBottom: 8 }}>
                <strong>{result.skill_id ?? result.skill}</strong> v{result.version} ·{" "}
                <span className="mono">{result.duration_ms.toFixed(1)} ms</span>
              </div>
              <pre className="mono" style={{ overflowX: "auto", fontSize: 12, margin: 0 }}>
                {JSON.stringify(result.output, null, 2)}
              </pre>
            </div>
          ) : null}
        </div>
      )}
    </section>
  );
}
