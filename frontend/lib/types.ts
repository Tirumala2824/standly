export type Evidence = {
  update_id: number;
  employee: string;
  update_date: string | null;
  quote: string;
  subject?: string;
};

export type ReviewDecision = "accepted" | "dismissed" | "deferred" | "resolved" | "clarification_requested" | "edited";

export type DismissReason =
  | "not_a_dependency"
  | "not_a_blocker"
  | "already_resolved"
  | "wrong_person"
  | "wrong_commitment"
  | "duplicate"
  | "wrong_recommendation"
  | "other";

export type InsightReview = {
  decision: ReviewDecision;
  reason: DismissReason | null;
  note: string | null;
  edited_summary?: string | null;
  reviewer_name: string;
  reviewed_at: string;
};

export type InsightKind =
  | "circular_dependency"
  | "one_way_dependency"
  | "ambiguous_dependency"
  | "recurring_blocker"
  | "delayed_commitment";

export type InsightState = "open" | "accepted" | "deferred" | "dismissed" | "resolved" | "clarification_requested";

export type Insight = {
  id: string;
  kind: InsightKind;
  status: "potential" | "uncertain" | "confirmed";
  severity: "high" | "medium" | "low";
  title: string;
  body: string;
  employees: string[];
  employee_ids?: number[];
  candidates?: string[];
  evidence: Evidence[];
  recommended_action: string;
  review?: InsightReview | null;
  review_history?: InsightReview[];
  state?: InsightState;
  edited_summary?: string | null;
  new_evidence_since_review?: boolean;
  first_seen_date?: string;
  is_new?: boolean;
  needs_review?: boolean;
  days_reported?: number;
  first_seen?: string;
  actions?: Action[];
};

export type CommitmentEvent = {
  id: number;
  status: string;
  note: string | null;
  source_update_id: number | null;
  day: string | null;
  actor: string;
  created_at: string;
};

export type Commitment = {
  id: number;
  employee_id: number;
  employee_name: string;
  description: string;
  expected_date: string | null;
  status: string;
  effective_status: "open" | "in_progress" | "delayed" | "reported_done";
  reported_done: boolean;
  verified: boolean;
  verification_method?: string | null;
  verified_by?: string | null;
  verification_label?: string | null;
  blocker: string | null;
  source_update_id: number | null;
  source_date?: string | null;
  events?: CommitmentEvent[];
};

export type UpdateRow = {
  id: number;
  employee_id: number;
  call_id?: number | null;
  call_source?: string | null;
  employee_name: string;
  update_date: string;
  yesterday_update: string | null;
  previous_commitment_status: string;
  today_plan: string | null;
  blockers: string[];
  dependencies: string[];
  uncertain_dependencies: string[];
  notes?: string | null;
  expected_date?: string | null;
  extraction_method: string;
  corrected?: number;
};

export type Employee = {
  id: number;
  name: string;
  phone: string;
  role: string | null;
  team?: string;
  consent: boolean;
  calling_window_start: string;
  calling_window_end: string;
  timezone?: string;
  language?: string;
  skip_date?: string | null;
  skipping_today?: boolean;
  last_call?: { status: string; call_date: string | null; source: string } | null;
};

export type CallSource = "live" | "simulated" | "seed";

export type WebhookEventRow = { event_id: string; provider_status: string | null; result: string | null; received_at: string };

export type CallRecord = {
  id: number;
  employee_id: number;
  employee_name: string;
  execution_id: string | null;
  status: string;
  provider_status?: string | null;
  source: CallSource;
  is_simulated: boolean;
  call_date: string | null;
  duration_seconds: number | null;
  error: string | null;
  processing_status: string;
  processing_error: string | null;
  last_synced_at: string | null;
  updated_at: string | null;
  created_at: string;
  has_transcript: boolean;
  transcript_purged_at?: string | null;
  update_id?: number | null;
  retry_eligible?: boolean;
  transcript?: string | null;
};

export type CallDetail = CallRecord & {
  update: UpdateRow | null;
  commitment_events?: (CommitmentEvent & { description: string })[];
  promises?: PromiseRow[];
  corrections?: { field: string; old_value: string | null; new_value: string | null; corrected_by: string; created_at: string }[];
  webhook_events: WebhookEventRow[];
};

export type ReportSummary = {
  employees_registered: number;
  eligible_engineers: number;
  calls_completed: number;
  calls_pending: number;
  calls_failed: number;
  not_called_yet: number;
  skipped_today: number;
  updates_today: number;
  blockers_reported_today: number;
  active_blockers: number;
  commitments_incomplete: number;
  awaiting_verification: number;
  insight_count: number;
  new_insights: number;
  needs_review: number;
};

export type DailyReport = {
  date: string;
  team_filter: string | null;
  summary: ReportSummary;
  definitions: Record<string, string>;
  not_called_yet: { employee_id: number; employee: string }[];
  skipped: { employee_id: number; employee: string }[];
  insights: Insight[];
  team: {
    employee_id: number;
    employee: string;
    latest_update_date: string;
    yesterday_update: string | null;
    today_plan: string | null;
    blockers: string[];
    source_update_id: number;
    call_id: number | null;
    reported_today: boolean;
  }[];
};

export type Action = {
  id: number;
  insight_id: string | null;
  promise_id: number | null;
  kind: "coordinate_sync" | "follow_up_question" | "relay_eta";
  description: string;
  target_employee_id: number | null;
  target_name?: string | null;
  payload: Record<string, unknown>;
  state: "proposed" | "approved" | "rejected" | "delivered";
  decided_by: string | null;
  decided_at: string | null;
  decision_note: string | null;
  delivered_call_id: number | null;
  executes: string;
};

export type PromiseRow = {
  id: number;
  owner_id: number;
  owner_name?: string;
  beneficiary_id: number;
  beneficiary_name: string;
  subject: string;
  due_date: string | null;
  due_time: string | null;
  source_update_id: number | null;
  source_call_id?: number | null;
  quote: string | null;
  state: "open" | "delivered" | "cancelled";
  effective_state?: "open" | "past_due" | "delivered" | "cancelled";
  created_date: string | null;
};

export type GraphEdge = {
  from_id: number;
  to_id: number;
  from: string;
  to: string;
  subject: string;
  mutual: boolean;
  evidence: Evidence[];
};

export type DependencyGraphData = {
  as_of: string;
  nodes: { id: number; name: string; team: string }[];
  edges: GraphEdge[];
  promises: PromiseRow[];
};

export type TimelineEvent = {
  type: "update" | "commitment" | "promise";
  at: string;
  employee: string;
  update_id: number | null;
  call_id?: number | null;
  commitment_id?: number;
  source?: string | null;
  text: string;
};

export type DemoScenario = {
  id: string;
  employee: string;
  title: string;
  shows: string[];
  duration_seconds: number;
  lines: number;
};

export type DemoStatus = {
  mode: "local" | "demo" | "production";
  is_demo: boolean;
  clock: string;
  clock_pinned: boolean;
  bolna_live: boolean;
  scenarios: DemoScenario[];
};

export type SimulationResult = {
  call_id: number;
  execution_id: string;
  source: "simulated";
  context_sent: Record<string, unknown>;
  trace: { step: string; status?: string; result?: string; detail: string }[];
  update: UpdateRow | null;
};

export type AgentState = "idle" | "connecting" | "listening" | "thinking" | "speaking" | "error";

export type CitedSource = {
  update_id: number;
  call_id?: number | null;
  employee: string;
  date: string | null;
  quote: string;
};

export type AgentReply = {
  question: string;
  spoken: string;
  lead: string;
  items: string[];
  sources: CitedSource[];
  matchedInsightId?: string;
  grounded?: boolean;
  intent?: string;
};

export type AccountView = {
  id: string;
  name: string;
  email: string;
  title: string;
  team: string;
  roleId: string;
  active: boolean;
  source: string;
  createdAt: string;
  updatedAt: string;
};

export type SessionView = {
  id: string;
  created_at: string;
  last_seen_at: string;
  expires_at: string;
  user_agent: string;
  ip_address: string;
  is_current: boolean;
};

export type ConnectorCatalogField = {
  key: string;
  label: string;
  required: boolean;
  placeholder?: string;
  description?: string;
};

export type ConnectorCatalogEntry = {
  kind: string;
  display_name: string;
  description: string;
  config_fields: ConnectorCatalogField[];
  secret_fields: ConnectorCatalogField[];
};

export type ConnectorView = {
  id: string;
  kind: string;
  name: string;
  enabled: boolean;
  config: Record<string, unknown>;
  secrets: Record<string, string>;
  last_tested_at: string | null;
  last_test_ok: boolean | null;
  last_test_message: string | null;
  created_at: string;
  updated_at: string;
};

export type SkillMetadata = {
  id: string;
  name: string;
  version: string;
  description: string;
  category: string;
  input_schema: Record<string, unknown>;
  output_schema: Record<string, unknown>;
  config_schema?: Record<string, unknown>;
  required_permissions?: string[];
  requires_human_approval?: boolean;
  timeout_seconds?: number;
  enabled?: boolean;
  state?: string;
};

export type SkillRunResult = {
  skill?: string;
  skill_id?: string;
  version: string;
  ok?: boolean;
  duration_ms: number;
  output: Record<string, unknown>;
  approval_required?: boolean;
};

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
