import type { Metadata } from "next";
import AccessRestricted from "@/components/AccessRestricted";
import ConnectorsPanel from "@/components/ConnectorsPanel";
import McpPanel from "@/components/McpPanel";
import PluginsPanel from "@/components/PluginsPanel";
import SkillsPanel from "@/components/SkillsPanel";
import { getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission } from "@/lib/rbac";
import type {
  ConnectorCatalogEntry,
  ConnectorView,
  McpInfo,
  PluginManifest,
  SkillMetadata,
} from "@/lib/types";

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
        resource="Integrations, Plugins & AI Skills"
      />
    );
  }

  const [connData, skillData, pluginData, mcpData] = await Promise.all([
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
    canConnectors || canSkills
      ? getJSONOr<{ plugins: PluginManifest[]; reachable?: boolean }>("/api/plugins", cookieHeader, {
          plugins: [],
          reachable: false,
        })
      : Promise.resolve({ plugins: [], reachable: false }),
    canSkills
      ? getJSONOr<McpInfo>("/api/mcp/info", cookieHeader, {
          name: "standly-mcp",
          reachable: false,
          tools_count: 0,
          resources_count: 0,
          tools: [],
          resources: [],
        })
      : Promise.resolve({
          name: "standly-mcp",
          reachable: false,
          tools_count: 0,
          resources_count: 0,
          tools: [],
          resources: [],
        }),
  ]);

  const aiReachable = skillData.reachable ?? skillData.skills.length > 0;
  const pluginsReachable = pluginData.reachable ?? pluginData.plugins.length > 0;

  return (
    <div className="stack-lg">
      <header className="hero-panel">
        <div className="page-meta">
          <span>
            <span className="mono">{connData.connectors.length}</span> configured connectors
          </span>
          <span>
            <span className="mono">{pluginData.plugins.length}</span> plugins
          </span>
          <span>
            <span className="mono">{skillData.skills.length}</span> AI skills
          </span>
          <span>
            <span className="mono">{mcpData.tools_count}</span> MCP tools
          </span>
        </div>
        <h1>Integrations, plugins &amp; MCP</h1>
        <p>
          Configure external connectors with encrypted credential storage, manage lifecycle and human-in-the-loop
          approval for plugins and AI skills, and inspect the guarded Model Context Protocol (MCP) server.
        </p>
      </header>

      {canConnectors ? (
        <ConnectorsPanel connectors={connData.connectors} catalog={connData.catalog} />
      ) : null}

      {canConnectors || canSkills ? (
        <PluginsPanel
          plugins={pluginData.plugins}
          reachable={pluginsReachable}
          canManage={canConnectors}
        />
      ) : null}

      {canSkills ? (
        <SkillsPanel skills={skillData.skills} aiReachable={aiReachable} canManage={canConnectors} />
      ) : null}

      {canSkills ? <McpPanel info={mcpData} /> : null}
    </div>
  );
}
