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
export type AccountView = Schemas["AccountView"];
export type SessionView = Schemas["SessionView"];
export type ConnectorCatalogField = Schemas["ConnectorCatalogField"];
export type ConnectorCatalogEntry = Schemas["ConnectorCatalogEntry"];
export type McpToolView = Schemas["McpToolView"];
export type ConnectorView = Schemas["ConnectorView"];
export type SkillMetadata = Schemas["SkillMetadata"];
export type SkillRunResult = Schemas["SkillRunResult"];

// UI-only voice orb state (not an API contract type)
export type AgentState = "idle" | "listening" | "thinking" | "speaking";
