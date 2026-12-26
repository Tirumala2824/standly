import Link from "next/link";
import { Tag } from "@/components/Tags";
import type { DemoStatus, Employee, MetaSummary, VoiceStatusResponse } from "@/lib/types";

export type SetupStep = {
  id: string;
  title: string;
  description: string;
  done: boolean;
  statusLabel: string;
  href: string;
  cta: string;
  secondaryHref?: string;
  secondaryCta?: string;
};

export function deriveSetupSteps({
  employees,
  voiceStatus,
  status,
  meta,
  updatesToday,
  callsCompleted,
  canManageConnectors,
  canManageAccounts,
}: {
  employees: Employee[];
  voiceStatus: VoiceStatusResponse | null;
  status: DemoStatus | null;
  meta: MetaSummary | null;
  updatesToday: number;
  callsCompleted: number;
  canManageConnectors: boolean;
  canManageAccounts: boolean;
}): SetupStep[] {
  const consentedCount = employees.filter((e) => e.consent).length;
  const hasEngineers = employees.length > 0;
  const hasConsent = consentedCount > 0;
  const voiceConfigured = Boolean(voiceStatus?.configured || status?.bolna_live);
  const totalUpdates = meta?.total_updates_count ?? 0;
  const hasStandup = totalUpdates > 0 || updatesToday > 0 || callsCompleted > 0;

  return [
    {
      id: "roster",
      title: "Add engineers to your roster",
      description:
        "Add engineers individually or upload a validated CSV to onboard your team in one step.",
      done: hasEngineers,
      statusLabel: hasEngineers
        ? `${employees.length} engineer${employees.length === 1 ? "" : "s"} added`
        : "0 engineers",
      href: "/team",
      cta: hasEngineers ? "Manage roster" : "Add or import engineers",
      secondaryHref: canManageAccounts ? "/accounts" : undefined,
      secondaryCta: canManageAccounts ? "Provision login accounts" : undefined,
    },
    {
      id: "consent",
      title: "Confirm call consent & calling windows",
      description:
        "Standly only dials engineers who have opted in (consent = true) inside their calling window (default 10:00–18:00 IST).",
      done: hasConsent,
      statusLabel: hasConsent
        ? `${consentedCount} of ${employees.length} consented`
        : "0 consented",
      href: "/team",
      cta: "Review consent on Team",
    },
    {
      id: "voice",
      title: "Check voice provider status",
      description:
        "Verify that Bolna AI (or your configured voice connector) is ready before initiating live standup calls.",
      done: voiceConfigured,
      statusLabel: voiceConfigured
        ? `${voiceStatus?.provider ?? "Bolna AI"} ready`
        : "Not configured",
      href: canManageConnectors ? "/integrations" : "/calls",
      cta: canManageConnectors ? "Configure voice provider" : "Open calls console",
    },
    {
      id: "standup",
      title: "Run your first standup",
      description:
        "Initiate your first standup call from Team or Calls so commitments, blockers, and dependencies populate Today.",
      done: hasStandup,
      statusLabel: hasStandup
        ? `${Math.max(totalUpdates, updatesToday)} update${Math.max(totalUpdates, updatesToday) === 1 ? "" : "s"} recorded`
        : "Not run yet",
      href: "/calls",
      cta: "Open Calls",
    },
  ];
}

export default function SetupChecklist({
  steps,
  compact = false,
}: {
  steps: SetupStep[];
  compact?: boolean;
}) {
  const completedCount = steps.filter((s) => s.done).length;

  return (
    <section
      className="panel setup-checklist"
      aria-labelledby="setup-checklist-h"
      data-compact={compact ? "true" : undefined}
    >
      <div className="panel-head">
        <div>
          <h2 id="setup-checklist-h">Workspace setup checklist</h2>
          <p className="panel-sub" style={{ marginTop: 4, marginBottom: 0 }}>
            Derived automatically from your live workspace state. Each step checks itself off as you go.
          </p>
        </div>
        <span className="count">
          {completedCount} of {steps.length} complete
        </span>
      </div>

      <ol className="setup-step-list">
        {steps.map((step, index) => (
          <li key={step.id} className="setup-step" data-done={step.done ? "true" : "false"}>
            <span className="setup-step-mark" aria-hidden="true">
              {step.done ? "✓" : index + 1}
            </span>
            <div className="setup-step-body">
              <div className="setup-step-top">
                <span className="setup-step-title">{step.title}</span>
                <Tag tone={step.done ? "pos" : "quiet"}>{step.statusLabel}</Tag>
              </div>
              <p className="setup-step-desc">{step.description}</p>
              <div className="setup-step-actions">
                <Link href={step.href} className={step.done ? "btn-ghost btn-sm" : "btn-ink btn-sm"}>
                  {step.cta}
                </Link>
                {step.secondaryHref && step.secondaryCta ? (
                  <Link href={step.secondaryHref} className="btn-ghost btn-sm">
                    {step.secondaryCta}
                  </Link>
                ) : null}
              </div>
            </div>
          </li>
        ))}
      </ol>
    </section>
  );
}
