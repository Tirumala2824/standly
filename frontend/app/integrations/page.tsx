import type { Metadata } from "next";
import AccessRestricted from "@/components/AccessRestricted";
import ConnectorsPanel from "@/components/ConnectorsPanel";
import IncidentBanner, { type IncidentItem } from "@/components/IncidentBanner";
import McpPanel from "@/components/McpPanel";
import McpServersPanel from "@/components/McpServersPanel";
import PluginsPanel from "@/components/PluginsPanel";
import SkillsPanel from "@/components/SkillsPanel";
import { getJSONOr } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { hasPermission } from "@/lib/rbac";
import type {
  ConnectorCatalogEntry,
  ConnectorView,
  McpInfo,
  McpPolicyInfo,
  McpServerView,
  PluginManifest,
  SkillMetadata,
} from "@/lib/types";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Integrations",
};

const DEFAULT_MCP_POLICY: McpPolicyInfo = {
  stdio_allowlist_configured: false,
  stdio_allowlist: [],
  default_timeout_ms: 15000,
  max_timeout_ms: 60000,
  require_approval_writes_default: true,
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

  const [connData, mcpServers, skillData, pluginData, mcpInfo] = await Promise.all([
    canConnectors
      ? getJSONOr<{ connectors: ConnectorView[]; catalog: ConnectorCatalogEntry[] }>(
          "/api/connectors",
          cookieHeader,
          { connectors: [], catalog: [] },
        )
      : Promise.resolve({ connectors: [], catalog: [] }),
    canConnectors
      ? getJSONOr<{ servers: McpServerView[]; policy: McpPolicyInfo }>(
          "/api/mcp/servers",
          cookieHeader,
          { servers: [], policy: DEFAULT_MCP_POLICY },
        )
      : Promise.resolve({ servers: [], policy: DEFAULT_MCP_POLICY }),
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
  const mcpToolCount = mcpServers.servers.reduce((acc, s) => acc + s.tools.length, 0);
  const failedMcpServers = canConnectors
    ? mcpServers.servers.filter((s) => s.enabled && s.last_test_ok === false)
    : [];
  const incidentItems: IncidentItem[] = [
    {
      id: "integrations-mcp-servers-failed",
      count: failedMcpServers.length,
      summary: `${failedMcpServers.length} MCP ${failedMcpServers.length === 1 ? "server test" : "server tests"} failed`,
      href: "#mcp-servers-h",
      actionLabel: "Inspect MCP servers ↓",
      severity: "critical",
    },
    {
      id: "integrations-plugins-offline",
      count: (canConnectors || canSkills) && !pluginsReachable ? 1 : 0,
      summary: "Plugins runtime unreachable",
      href: "#plugins-h",
      actionLabel: "Check Plugins runtime ↓",
      severity: "critical",
    },
    {
      id: "integrations-ai-offline",
      count: canSkills && !aiReachable ? 1 : 0,
      summary: "AI skills service unreachable",
      href: "#skills-h",
      actionLabel: "Check AI skills ↓",
      severity: "critical",
    },
    {
      id: "integrations-mcp-offline",
      count: canSkills && !mcpInfo.reachable ? 1 : 0,
      summary: "MCP server unreachable",
      href: "#mcp-h",
      actionLabel: "Check MCP server ↓",
      severity: "critical",
    },
  ];

  return (
    <>
      <IncidentBanner routeKey="integrations" items={incidentItems} />
      <div className="stack-lg">
      <header className="hero-panel">
        <div className="page-meta">
          <span>
            <span className="mono">{connData.connectors.length}</span> configured connectors
          </span>
          {canConnectors ? (
            <span>
              <span className="mono">{mcpServers.servers.length}</span> MCP servers (
              <span className="mono">{mcpToolCount}</span> tools)
            </span>
          ) : null}
          <span>
            <span className="mono">{pluginData.plugins.length}</span> plugins
          </span>
          <span>
            <span className="mono">{skillData.skills.length}</span> AI skills
          </span>
          <span>
            <span className="mono">{mcpInfo.tools_count}</span> MCP server tools
          </span>
        </div>
        <h1>Integrations, plugins &amp; MCP</h1>
        <p>
          Configure external connectors (Bolna Voice, Slack, GitHub, Linear/Jira, Outbound Webhooks) and external MCP
          tool servers with encrypted credential storage, manage lifecycle and human-in-the-loop approval for plugins
          and AI skills, and inspect the guarded Model Context Protocol (MCP) server and the modular intelligence
          skills hosted by the Python AI microservice.
        </p>
      </header>

      {canConnectors ? (
        <McpServersPanel servers={mcpServers.servers} policy={mcpServers.policy} />
      ) : null}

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

      {canSkills ? <McpPanel info={mcpInfo} /> : null}
      </div>
    </>
  );
}
