import type { components } from "./generated/openapi";

export type { components, paths } from "./generated/openapi";

type Schemas = components["schemas"];

export type Evidence = Schemas["Evidence"];
export type MetaSummary = Schemas["MetaSummary"];
export type ReviewDecision = Schemas["ReviewDecision"];
export type DismissReason = Schemas["DismissReason"];
export type InsightReview = Schemas["InsightReview"];
export type InsightKind = Schemas["InsightKind"];
export type InsightState = Schemas["InsightState"];
export type Insight = Schemas["Insight"];
export type CommitmentEvent = Schemas["CommitmentEvent"];
export type Commitment = Schemas["Commitment"];
export type UpdateRow = Schemas["UpdateRow"];
export type Employee = Schemas["Employee"];
export type ImportRowError = Schemas["ImportRowError"];
export type BulkEmployeeImportRow = Schemas["BulkEmployeeImportRow"];
export type BulkEmployeeImportRequest = Schemas["BulkEmployeeImportRequest"];
export type EmployeeImportPreviewRow = Schemas["EmployeeImportPreviewRow"];
export type BulkEmployeeImportResponse = Schemas["BulkEmployeeImportResponse"];
export type CallSource = Schemas["CallSource"];
export type WebhookEventRow = Schemas["WebhookEventRow"];
export type CallRecord = Schemas["CallRecord"];
export type CallDetail = Schemas["CallDetail"];
export type ReportSummary = Schemas["ReportSummary"];
export type DailyReport = Schemas["DailyReport"];
export type Action = Schemas["Action"];
export type PromiseRow = Schemas["PromiseRow"];
export type GraphEdge = Schemas["GraphEdge"];
export type DependencyGraphData = Schemas["DependencyGraphData"];
export type TimelineEvent = Schemas["TimelineEvent"];
export type DemoScenario = Schemas["DemoScenario"];
export type DemoStatus = Schemas["DemoStatus"];
export type SimulationResult = Schemas["SimulationResult"];
export type CitedSource = Schemas["CitedSource"];
export type AgentReply = Schemas["AgentReply"];
export type VoiceStatusResponse = Schemas["VoiceStatusResponse"];
export type AccountView = Schemas["AccountView"];
export type BulkAccountImportRow = Schemas["BulkAccountImportRow"];
export type BulkAccountImportRequest = Schemas["BulkAccountImportRequest"];
export type AccountImportPreviewRow = Schemas["AccountImportPreviewRow"];
export type BulkAccountImportResponse = Schemas["BulkAccountImportResponse"];
export type SessionView = Schemas["SessionView"];
export type ConnectorCatalogField = Schemas["ConnectorCatalogField"];
export type ConnectorCatalogEntry = Schemas["ConnectorCatalogEntry"];
export type ConnectorView = Schemas["ConnectorView"];
export type SkillMetadata = Schemas["SkillMetadata"];
export type SkillRunResult = Schemas["SkillRunResult"];

// UI-only voice orb state (not an API contract type)
export type AgentState =
  | "idle"
  | "connecting"
  | "listening"
  | "thinking"
  | "speaking"
  | "cancelled"
  | "error";

export type PluginManifest = {
  id: string;
  name: string;
  version: string;
  description: string;
  category: string;
  author?: string;
  config_schema?: Record<string, unknown>;
  input_schema?: Record<string, unknown>;
  required_permissions?: string[];
  requires_human_approval: boolean;
  timeout_seconds?: number;
  enabled: boolean;
  state: string;
  config?: Record<string, unknown>;
};

export type PluginExecuteResult = {
  plugin_id: string;
  version: string;
  ok: boolean;
  duration_ms: number;
  output: Record<string, unknown>;
  warnings?: string[];
  approval_required?: boolean;
  approval_proposal?: {
    proposal_id: string;
    summary: string;
    reason: string;
    required_permission: string;
  } | null;
};

export type McpTool = {
  name: string;
  description: string;
  inputSchema?: Record<string, unknown>;
  annotations?: {
    extensionType?: string;
    extensionId?: string;
    readOnlyHint?: boolean;
    requiresHumanApproval?: boolean;
    requiredPermissions?: string[];
  };
};

export type McpResource = {
  uri: string;
  name: string;
  description: string;
  mimeType: string;
};

export type McpInfo = {
  name: string;
  version?: string;
  protocolVersion?: string;
  reachable?: boolean;
  transports?: string[];
  tools_count: number;
  resources_count: number;
  safeguards?: string[];
  tools: McpTool[];
  resources: McpResource[];
};

export type McpToolView = {
  name: string;
  description: string;
  input_schema: Record<string, unknown>;
  output_schema: Record<string, unknown>;
  annotations: Record<string, unknown>;
  required_permission: string;
  require_approval: boolean;
  is_mutating: boolean;
  discovered_at: string;
};

export type McpResourceView = {
  uri: string;
  name: string;
  description: string;
  mime_type: string | null;
  discovered_at: string;
};

export type McpPromptView = {
  name: string;
  description: string;
  arguments: unknown;
  discovered_at: string;
};

export type McpServerView = {
  id: string;
  name: string;
  transport: "streamable_http" | "stdio";
  enabled: boolean;
  url: string | null;
  command: string | null;
  args: string[];
  env_keys: string[];
  headers: Record<string, string>;
  secrets: Record<string, string>;
  timeout_ms: number;
  default_permission: string;
  require_approval_for_writes: boolean;
  protocol_version: string | null;
  server_info: Record<string, unknown>;
  capabilities: Record<string, unknown>;
  last_tested_at: string | null;
  last_test_ok: boolean | null;
  last_test_message: string | null;
  last_refreshed_at: string | null;
  created_at: string;
  updated_at: string;
  tools: McpToolView[];
  resources: McpResourceView[];
  prompts: McpPromptView[];
};

export type McpPolicyInfo = {
  stdio_allowlist_configured: boolean;
  stdio_allowlist: string[];
  default_timeout_ms: number;
  max_timeout_ms: number;
  require_approval_writes_default: boolean;
};
