"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { errorText, postJSON } from "@/lib/api";
import type { SkillMetadata, SkillRunResult } from "@/lib/types";
import SortableTable from "./SortableTable";
import { Tag } from "./Tags";

const DEFAULT_SAMPLE_INPUTS: Record<string, string> = {
  "standup-extraction": JSON.stringify(
    {
      transcript:
        "Yesterday I finished the auth migration. Today I am wiring up the billing tests. Blocked on Vikram for staging API keys.",
      employee_name: "Divya Rao",
      known_names: ["Vikram Singh"],
      today: "2026-04-20",
    },
    null,
    2,
  ),
  "daily-brief-synthesis": JSON.stringify(
    {
      date: "2026-04-20",
      summary: {
        calls_completed: 5,
        eligible_engineers: 6,
        calls_pending: 1,
        calls_failed: 0,
        skipped_today: 0,
        commitments_incomplete: 2,
        awaiting_verification: 1,
        active_blockers: 1,
        new_insights: 1,
      },
      insights: [
        {
          id: "ins-1",
          title: "Staging API keys blocking billing tests",
          severity: "medium",
          state: "open",
          body: "Divya Rao is waiting on Vikram Singh for staging API keys.",
          recommended_action: "Confirm ETA for staging API keys.",
          evidence: [
            {
              update_id: 10,
              employee: "Divya Rao",
              update_date: "2026-04-20",
              quote: "Blocked on Vikram for staging API keys.",
            },
          ],
        },
      ],
    },
    null,
    2,
  ),
  "commitment-matching": JSON.stringify(
    {
      open_commitments: [
        { id: 1, description: "Finish the auth migration", status: "open" },
        { id: 2, description: "Wire up billing tests", status: "open" },
      ],
      update: {
        employee_name: "Divya Rao",
        yesterday_update:
          "I finished the auth migration, but billing tests are still blocked on staging keys.",
        previous_commitment_status: "in_progress",
        blockers: ["Billing tests are blocked on staging keys."],
      },
    },
    null,
    2,
  ),
  "dependency-detection": JSON.stringify(
    {
      names: { "1": "Rahul Mehta", "2": "Priya Nair" },
      as_of: "2026-04-20",
      updates: [
        {
          id: 10,
          employee_id: 1,
          update_date: "2026-04-20",
          blockers: ["Waiting on Priya Nair for frontend API requirements"],
          dependencies: [],
        },
        {
          id: 11,
          employee_id: 2,
          update_date: "2026-04-20",
          blockers: ["Blocked on Rahul Mehta for backend API documentation"],
          dependencies: [],
        },
      ],
    },
    null,
    2,
  ),
  "blocker-clustering": JSON.stringify(
    {
      names: { "1": "Arjun Verma" },
      updates: [
        { id: 1, employee_id: 1, update_date: "2026-04-18", blockers: ["Waiting for test credentials"] },
        { id: 2, employee_id: 1, update_date: "2026-04-19", blockers: ["Test credentials still pending"] },
        {
          id: 3,
          employee_id: 1,
          update_date: "2026-04-20",
          blockers: ["Cannot start testing without test credentials"],
        },
      ],
    },
    null,
    2,
  ),
  "eta-broker": JSON.stringify(
    {
      employee_id: 1,
      update_date: "2026-04-20",
      roster: { "1": "Rahul Mehta", "2": "Priya Nair" },
      updates: [
        {
          id: 5,
          employee_id: 2,
          update_date: "2026-04-20",
          blockers: ["Waiting on Rahul Mehta for backend API documentation"],
          dependencies: [],
        },
      ],
      update: {
        employee_name: "Rahul Mehta",
        today_plan: "I will share the backend API documentation with Priya Nair by 3 PM.",
      },
    },
    null,
    2,
  ),
  "ask-standly": JSON.stringify(
    {
      question: "What should I review first?",
      date: "2026-04-20",
      updates: [{ id: 10, employee_name: "Rahul Mehta", update_date: "2026-04-20" }],
      insights: [
        {
          id: "ins-1",
          title: "Potential dependency conflict: Rahul Mehta and Priya Nair",
          severity: "high",
          needs_review: true,
          recommended_action: "Coordinate a 15-minute sync.",
          evidence: [
            { update_id: 10, employee: "Rahul Mehta", update_date: "2026-04-20", quote: "Waiting on Priya" },
          ],
        },
      ],
      commitments: [],
    },
    null,
    2,
  ),
};

export default function SkillsPanel({
  skills,
  aiReachable,
  canManage = false,
}: {
  skills: SkillMetadata[];
  aiReachable: boolean;
  canManage?: boolean;
}) {
  const router = useRouter();
  const defaultSkill = skills.find((s) => s.id === "standup-extraction") ?? skills[0];
  const [selectedId, setSelectedId] = useState(defaultSkill?.id ?? "standup-extraction");
  const [inputJson, setInputJson] = useState(
    DEFAULT_SAMPLE_INPUTS[defaultSkill?.id ?? "standup-extraction"] ?? "{}",
  );
  const [running, setRunning] = useState(false);
  const [rowBusy, setRowBusy] = useState<string | null>(null);
  const [healthMsg, setHealthMsg] = useState<string | null>(null);
  const [result, setResult] = useState<SkillRunResult | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const selectedSkill = skills.find((s) => s.id === selectedId) ?? defaultSkill;

  function onSelect(id: string) {
    setSelectedId(id);
    setInputJson(DEFAULT_SAMPLE_INPUTS[id] ?? "{}");
    setResult(null);
    setErr(null);
  }

  async function onCheckHealth(s: SkillMetadata) {
    setRowBusy(s.id);
    setErr(null);
    try {
      const res = await fetch(`/api/skills/${encodeURIComponent(s.id)}/health`, {
        credentials: "include",
        cache: "no-store",
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        setErr(errorText(data, `Could not check health for ${s.name}`));
        return;
      }
      const h = data as { ok: boolean; state: string; message: string };
      setHealthMsg(`${s.name}: ${h.ok ? "healthy" : "unhealthy"} (${h.state}) — ${h.message}`);
    } catch {
      setErr(`Could not check health for ${s.name}`);
    } finally {
      setRowBusy(null);
    }
  }

  async function onToggle(s: SkillMetadata) {
    setRowBusy(s.id);
    setErr(null);
    try {
      const res = await postJSON(`/api/skills/${encodeURIComponent(s.id)}/toggle`, {
        enabled: s.enabled === false,
      });
      if (!res.ok) {
        setErr(errorText(res.data, "Could not update skill state"));
        return;
      }
      router.refresh();
    } finally {
      setRowBusy(null);
    }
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

      {healthMsg ? (
        <div className="callout-dashed" role="status">
          {healthMsg}
        </div>
      ) : null}

      {skills.length === 0 ? (
        <div className="empty-box">
          No skills returned. Ensure <span className="mono">ai-service</span> is running on{" "}
          <span className="mono">STANDLY_AI_SERVICE_URL</span>.
        </div>
      ) : (
        <div className="stack-lg">
          <SortableTable
            label="Available skills"
            rows={skills}
            rowKey={(s) => s.id}
            defaultSort={{ key: "name", direction: "ascending" }}
            columns={[
              {
                key: "name",
                label: "Skill",
                sortType: "text",
                sortValue: (s) => s.name,
                render: (s) => (
                  <>
                    <div className="cell-name" style={{ display: "inline-flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                      <span>{s.name}</span>
                      <Tag tone="quiet">{s.id}</Tag>
                    </div>
                    <div className="cell-sub">{s.description}</div>
                  </>
                ),
              },
              {
                key: "version",
                label: "Version",
                className: "mono",
                sortType: "text",
                sortValue: (s) => s.version,
                render: (s) => `v${s.version}`,
              },
              {
                key: "category",
                label: "Category",
                cellClassName: "cell-nowrap",
                sortType: "text",
                sortValue: (s) => s.category,
                render: (s) => <Tag tone="quiet">{s.category}</Tag>,
              },
              {
                key: "status",
                label: "Status",
                cellClassName: "cell-nowrap",
                sortType: "text",
                sortValue: (s) => (s.enabled === false ? "Disabled" : "Active"),
                render: (s) => (s.enabled === false ? <Tag tone="neg">Disabled</Tag> : <Tag tone="pos">Active</Tag>),
              },
              {
                key: "actions",
                label: "Actions",
                className: "cell-actions",
                sortable: false,
                render: (s) => (
                  <div className="cell-actions-row">
                    <button
                      type="button"
                      className="btn-ghost btn-sm"
                      disabled={rowBusy === s.id || !aiReachable}
                      onClick={() => void onCheckHealth(s)}
                    >
                      Health
                    </button>
                    {canManage ? (
                      <button
                        type="button"
                        className="btn-ghost btn-sm"
                        disabled={rowBusy === s.id || !aiReachable}
                        onClick={() => void onToggle(s)}
                      >
                        {s.enabled === false ? "Enable" : "Disable"}
                      </button>
                    ) : null}
                    <button
                      type="button"
                      className={selectedId === s.id ? "btn-ink btn-sm" : "btn-ghost btn-sm"}
                      onClick={() => onSelect(s.id)}
                    >
                      {selectedId === s.id ? "Selected" : "Inspect"}
                    </button>
                  </div>
                ),
              },
            ]}
          />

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
              <button
                type="submit"
                className="btn-ink"
                disabled={running || !aiReachable || selectedSkill?.enabled === false}
              >
                {running ? "Running skill…" : `Run ${selectedId}`}
              </button>
            </div>
          </form>

          {err ? (
            <div className="callout-warn" role="alert">
              {err}
            </div>
          ) : null}
          {result ? (
            <div className="callout-dashed">
              <div style={{ marginBottom: 8 }}>
                <strong>{result.skill_id}</strong> v{result.version} ·{" "}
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
