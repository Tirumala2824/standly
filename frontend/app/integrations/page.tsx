import type { Metadata } from "next";
import AccessRestricted from "@/components/AccessRestricted";
import ConnectorsPanel from "@/components/ConnectorsPanel";
import SkillsPanel from "@/components/SkillsPanel";
import { getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission } from "@/lib/rbac";
import type { ConnectorCatalogEntry, ConnectorView, SkillMetadata } from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Integrations",
};

export default async function IntegrationsPage() {
  const { session, cookieHeader } = await requireSession("/integrations");
  const canConnectors = hasPermission(session.permissions, "connectors:manage");
  const canSkills = hasPermission(session.permissions, "skills:run");

  if (!canConnectors && !canSkills) {
    return (
      <AccessRestricted
        roleLabel={session.roleLabel}
        missingPermission="connectors:manage"
        resource="Integrations & AI Skills"
      />
    );
  }

  const [connData, skillData] = await Promise.all([
    canConnectors
      ? getJSONOr<{ connectors: ConnectorView[]; catalog: ConnectorCatalogEntry[] }>(
          "/api/connectors",
          cookieHeader,
          { connectors: [], catalog: [] },
        )
      : Promise.resolve({ connectors: [], catalog: [] }),
    canSkills
      ? getJSONOr<{ skills: SkillMetadata[]; reachable?: boolean }>("/api/skills", cookieHeader, {
          skills: [],
          reachable: false,
        })
      : Promise.resolve({ skills: [], reachable: false }),
  ]);

  const aiReachable = skillData.reachable ?? skillData.skills.length > 0;

  return (
    <div className="stack-lg">
      <header className="hero-panel">
        <div className="page-meta">
          <span>
            <span className="mono">{connData.connectors.length}</span> configured connectors
          </span>
          <span>
            <span className="mono">{connData.catalog.length}</span> connector plugins
          </span>
          <span>
            <span className="mono">{skillData.skills.length}</span> AI skills
          </span>
        </div>
        <h1>Integrations & skills</h1>
        <p>
          Configure external connectors (Bolna Voice, Slack, GitHub, Linear/Jira, Outbound Webhooks, and Streamable HTTP
          MCP servers) with encrypted credential storage, and inspect or run modular intelligence skills hosted by the
          Python AI microservice.
        </p>
      </header>

      {canConnectors ? (
        <ConnectorsPanel connectors={connData.connectors} catalog={connData.catalog} />
      ) : null}

      {canSkills ? <SkillsPanel skills={skillData.skills} aiReachable={aiReachable} /> : null}
    </div>
  );
}
