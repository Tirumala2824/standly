export type Evidence = {
  update_id: number;
  employee: string;
  update_date: string | null;
  quote: string;
};

export type ReviewDecision = "accepted" | "dismissed" | "deferred";

export type DismissReason = "not_a_dependency" | "already_resolved" | "wrong_person" | "duplicate" | "other";

export type InsightReview = {
  decision: ReviewDecision;
  reason: DismissReason | null;
  note: string | null;
  reviewer_name: string;
  reviewed_at: string;
};

export type Insight = {
  id: string;
  kind: "circular_dependency" | "one_way_dependency" | "recurring_blocker" | "delayed_commitment";
  status: "potential" | "uncertain" | "confirmed";
  severity: "high" | "medium" | "low";
  title: string;
  body: string;
  employees: string[];
  evidence: Evidence[];
  recommended_action: string;
  review?: InsightReview | null;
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
  blocker: string | null;
  source_update_id: number | null;
};

export type UpdateRow = {
  id: number;
  employee_id: number;
  call_id?: number | null;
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
};

export type Employee = {
  id: number;
  name: string;
  phone: string;
  role: string | null;
  consent: boolean;
  calling_window_start: string;
  calling_window_end: string;
};

export type CallRecord = {
  id: number;
  employee_id: number;
  employee_name: string;
  execution_id: string | null;
  status: string;
  created_at: string;
  has_transcript: boolean;
  transcript?: string | null;
};

export type DailyReport = {
  date: string;
  summary: {
    employees_registered: number;
    calls_completed: number;
    calls_pending: number;
    blockers_reported_today: number;
    commitments_incomplete: number;
    insight_count: number;
  };
  insights: Insight[];
  team: {
    employee_id: number;
    employee: string;
    latest_update_date: string;
    yesterday_update: string | null;
    today_plan: string | null;
    blockers: string[];
    source_update_id: number;
  }[];
};

export type AgentState = "idle" | "listening" | "thinking" | "speaking";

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
};
