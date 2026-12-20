Product Requirements Document (PRD)
Standly — AI Scrum Accountability & Intelligence Agent
Version: 2.0
Document Type: Workshop Prototype
Product Category: Voice AI / AI-powered Team Intelligence
Voice Platform: Bolna AI
Backend: Python + FastAPI
LLM: Bolna-configured LLM
Database: SQLite / JSON
Frontend: React


Product Overview
1.1 Product Description
Standly is an AI-powered Scrum Accountability Agent that proactively calls software engineering employees to collect daily work updates, remembers previous commitments, identifies blockers, detects dependencies between employees, and provides actionable insights to Tech Leads.
Unlike traditional AI meeting assistants that primarily summarize conversations, Standly focuses on understanding what employees committed to, what has actually progressed, what remains incomplete, and what is preventing the team from moving forward.
Standly uses Bolna AI for voice-based employee conversations and a Python-based intelligence layer to maintain context and analyze progress across multiple days and employees.
1.2 Product Vision
Transform repetitive daily Scrum status collection into an intelligent, proactive team accountability process.
1.3 Tagline
"Your team's daily progress. Without the daily meeting."
1.4 Core Value Proposition
Standly doesn't just collect employee updates. It remembers commitments, understands progress, connects blockers, and tells Tech Leads what needs attention.


2. Problem Statement
Daily Scrum meetings help engineering teams communicate progress, plans, and blockers.
However, traditional Scrum status collection has several limitations:
Employees spend time attending meetings primarily to share repetitive updates.
Tech Leads manually collect and consolidate information.
Previous commitments are easily forgotten.
Repeated blockers may go unnoticed.
Dependencies between employees are not always visible.
Managers often discover delays after they have already affected the sprint.
Proposed Solution
Standly introduces an AI agent that individually contacts employees, conducts contextual Scrum conversations, remembers historical commitments, identifies blockers and dependencies, and generates actionable team intelligence.


3. Target Users
Primary User: Tech Lead / Scrum Master
Manage engineering teams.
Review daily employee updates.
Monitor commitments.
Identify blockers and dependencies.
Receive proactive alerts.
Review AI-generated recommendations.
Secondary User: Software Engineer
Receive scheduled AI calls.
Share daily progress.
Report blockers.
Respond to contextual follow-up questions.
Clarify pending commitments.


4. Core Product Workflow
Step 1: Team Setup
The Tech Lead:
Creates a team.
Adds employees.
Provides employee names and phone numbers.
Configures the daily calling schedule.
Step 2: Retrieve Historical Context
Before initiating a call, Standly retrieves:
Previous employee updates.
Outstanding commitments.
Previously reported blockers.
Expected completion dates.
Relevant dependencies involving other team members.
This context is provided to the Bolna agent dynamically.
Step 3: AI Outbound Calling
Standly initiates outbound calls using Bolna AI.
The agent asks:
What did you complete yesterday?
What are you planning to work on today?
Are you facing any blockers?
If previous commitments exist, Standly asks contextual follow-up questions.
Example:
"Yesterday, you mentioned that you would complete the authentication API today. Were you able to finish it?"
Step 4: Conversation Processing
After the call, the backend receives the call result and processes the conversation.
It extracts:
Yesterday's update.
Previous commitment status.
Today's plan.
Blockers.
Expected completion date, if provided.
Dependencies.
Additional notes.
Step 5: Intelligence Layer
The system analyzes employee responses against historical information and other employees' updates.
It identifies:
Completed commitments.
Incomplete commitments.
Delayed commitments.
Repeated blockers.
Cross-employee dependencies.
Potential delivery risks.
Step 6: Generate Team Insights
Standly consolidates individual updates and identifies situations requiring Tech Lead attention.
Step 7: Dashboard
The Tech Lead views:
Daily employee updates.
Commitment history.
Blocker summaries.
Dependency conflicts.
AI-generated recommendations.
Call completion status.


5. Core Intelligence Layer — Standly's Differentiator
This is the most important component of the product.
The intelligence layer should move Standly beyond a conventional voice bot.
5.1 Commitment Memory
Objective
Remember what each employee promised in previous conversations and verify progress during subsequent calls.
Example
Monday
Rahul: "I'll complete the authentication API by tomorrow."
System stores:
Employee: Rahul
Commitment: Complete authentication API
Expected date: Tuesday
Status: Open
Tuesday
Standly: "Yesterday, you committed to completing the authentication API. Is it completed?"
Rahul: "Not yet. I'm waiting for the API credentials."
System updates:
Status: In progress
Blocker: API credentials pending
Follow-up: Required
Wednesday
Standly: "Were you able to get the API credentials and complete the authentication work?"
The system uses previous conversations to maintain continuity.
Requirements
Store commitments separately from daily updates.
Associate commitments with employees.
Track expected completion dates.
Compare new responses against previous commitments.
Maintain commitment history.
Distinguish reported completion from independently verified completion.
5.2 Cross-Employee Dependency Detection
Objective
Identify blockers involving multiple employees by connecting information across individual conversations.
Example
Rahul — Backend Developer:
"I'm waiting for the frontend API requirements from Priya."
Priya — Frontend Developer:
"I'm waiting for the backend API documentation from Rahul."
Standly recognizes that both employees are waiting on each other.
Expected AI Output
Potential dependency conflict identified
Employee 1: Rahul
Employee 2: Priya
Issue: Both are waiting for inputs from each other.
Impact: Authentication integration may be delayed.
Recommended action: Tech Lead should coordinate the API contract discussion.
Requirements
Compare blockers across employees.
Identify shared task names and dependencies.
Recognize potential circular dependencies.
Link related employee updates.
Generate a human-readable explanation.
Flag uncertain relationships for review.
The AI must not assume every mention of another employee indicates a dependency.
5.3 Recurring Blocker Identification
Objective
Recognize blockers that remain unresolved across multiple days.
Example
Day 
Employee update
Monday 
Waiting for test credentials
Tuesday 
Credentials still pending
Wednesday 
Unable to start integration testing
Expected Insight
"Test credentials have been reported as a blocker for three consecutive days. This may affect integration testing."
Requirements
Track blockers across days.
Identify recurring issues.
Maintain blocker status.
Highlight unresolved blockers.
Recommend follow-up actions.
5.4 Proactive Escalation
Objective
Identify situations where human intervention may be required.
Possible triggers:
Commitment remains incomplete beyond its expected date.
Same blocker appears repeatedly.
Multiple employees report related dependencies.
Employee reports being unable to proceed.
A critical update is missing.
Example
Standly alert:
"Rahul's authentication task remains incomplete. The API credentials dependency has been unresolved for two days. Suggested action: Tech Lead to coordinate access."
Requirements
Generate actionable alerts.
Include evidence from employee updates.
Explain why an alert was generated.
Recommend the next action.
Require human review before making consequential decisions.
Standly must not independently evaluate employee performance or make disciplinary recommendations.
5.5 AI-Generated Daily Team Intelligence
Objective
Generate a consolidated report that explains not just what employees said, but what the team needs to address.
Example Report
Team Daily Summary
8 employees registered.
6 calls completed.
2 calls pending.
3 blockers reported.
2 commitments remain incomplete.
Key Insights
Rahul's authentication task is waiting on API credentials.
Priya and Rahul have a potential dependency conflict.
Test credentials have been reported as a recurring blocker.
Recommended Actions
Coordinate the API contract between Rahul and Priya.
Resolve test credential access.
Follow up on incomplete authentication work.
Every insight should be traceable to the source employee updates.


6. Functional Requirements
FR-01: Employee Management
Add employees.
Edit employee information.
Store phone numbers and consent status.
Associate employees with teams.
FR-02: Bolna Voice Integration
Initiate outbound calls through Bolna.
Use one configured agent with dynamic employee context.
Provide previous commitments.
Receive call status and results.
Handle unanswered and failed calls.
FR-03: Scrum Conversations
Introduce the AI assistant.
Ask standard Scrum questions.
Ask about previous commitments.
Ask contextual follow-up questions.
Collect blockers.
End conversations politely.
FR-04: Structured Update Extraction
Extract the following information:
{
"employee_name": "Rahul",
"yesterday_update": "Completed user API",
"previous_commitment_status": "completed",
"today_plan": "Authentication integration",
"blockers": [
"Waiting for frontend requirements"
],
"dependencies": [
"Priya - Frontend API requirements"
],
"call_status": "completed"
}
FR-05: Commitment Tracking
Store commitments.
Track completion status.
Compare historical and current updates.
Identify delayed commitments.
Maintain progress history.
FR-06: Dependency Detection
Compare blockers across employees.
Identify shared dependencies.
Highlight potential conflicts.
Generate recommendations.
FR-07: Recurring Blocker Detection
Identify blockers reported repeatedly.
Track unresolved blockers.
Highlight their duration.
Recommend follow-up actions.
FR-08: AI Report Generation
Generate employee summaries.
Generate team summaries.
Identify blockers and dependencies.
Generate recommendations.
Include supporting employee update references.
FR-09: Dashboard
Display:
Total employees.
Calls completed and pending.
Employee updates.
Open commitments.
Reported blockers.
Cross-team dependencies.
AI-generated insights.
Recommended actions.


7. Technical Architecture
Frontend
React
Responsibilities:
Team management.
Employee updates.
Call history.
Commitment history.
Blocker tracking.
AI insights dashboard.
Voice Engine
Bolna AI
Responsibilities:
Outbound calling.
Speech recognition.
Natural voice conversations.
Contextual follow-up questions.
Call execution and transcript availability.
Backend
Python + FastAPI
Responsibilities:
Employee management.
Call initiation.
Dynamic context generation.
Webhook handling.
Transcript processing.
Commitment management.
Intelligence orchestration.
Report generation.
LLM
Bolna-configured LLM for voice conversations.
Python backend uses an LLM-based extraction and analysis step where required.
For the workshop prototype, we can reuse the same configured LLM provider if accessible, rather than introducing an additional model platform.
Database
SQLite / JSON for the prototype.
Suggested entities:
Employees
Teams
Calls
Daily Updates
Commitments
Blockers
Dependencies
AI Insights
Architecture Flow
React Dashboard
|
v
FastAPI Backend
|
+---- Employee Management
|
+---- Historical Context Retrieval
|
+---- Bolna API
|         |
|         v
|      Outbound AI Calls
|         |
|         v
|      Employee Responses
|         |
|         v
|      Bolna Webhook
|
+---- Transcript Processing
|
+---- Commitment Intelligence
|
+---- Dependency Detection
|
+---- Blocker Analysis
|
v
Database
|
v
Daily Team Intelligence Report
|
v
React Dashboard


8. Prototype API Requirements
Method 
Endpoint 
Purpose
POST 
/api/employees 
Add employee
GET 
/api/employees 
List employees
POST 
/api/calls/initiate 
Initiate outbound call
POST 
/api/webhooks/bolna 
Receive Bolna events
GET 
/api/calls 
Retrieve call history
GET 
/api/updates 
Retrieve employee updates
GET 
/api/commitments 
Retrieve commitments
GET 
/api/insights 
Retrieve AI insights
GET 
/api/reports/daily 
Generate daily report


9. Workshop MVP Scope
Must Have
One engineering team.
Employee registration.
One configured Bolna agent.
Individual outbound calls.
Three Scrum questions.
Previous commitment context.
Call result and transcript processing.
Structured update extraction.
Basic commitment tracking.
Cross-employee dependency detection.
AI-generated team report.
Simple React dashboard.
Simplified Implementation
For the workshop:
Use a single configured Bolna agent.
Use manual call initiation instead of a full scheduling engine.
Use SQLite or JSON for persistence.
Use a basic LLM processing step.
Use simple rule-based checks alongside LLM analysis for commitment and dependency detection.
Use a small number of sample employees.
Use seeded historical updates to demonstrate multi-day memory.
Out of Scope
Multi-organization SaaS.
Subscription and billing.
Jira, GitHub and Slack integrations.
Advanced scheduling.
Production-grade infrastructure.
Enterprise analytics.
Automated employee performance evaluation.
Fully autonomous escalation.


10. Non-Functional Requirements
Secure API key storage.
Authenticated webhook processing.
Duplicate webhook protection.
Reliable call execution tracking.
Structured and validated LLM output.
Basic failure handling.
Employee consent and calling-hour restrictions.
Source evidence for generated insights.
Human review for consequential recommendations.


11. Workshop Demonstration Scenario
Scenario: Identify a Hidden Team Dependency
Initial Historical Context
Monday:
Rahul:
"I'll complete the authentication API."
Priya:
"I'll finish frontend authentication integration."
Tuesday — Standly Calls Employees
Standly calls Rahul:
Rahul:
"I couldn't complete the authentication API because I need the frontend API requirements."
Standly calls Priya:
Priya:
"I couldn't continue integration because I am waiting for the backend API documentation."
Intelligence Layer Analysis
Standly compares the two responses.
It identifies a potential circular dependency between Rahul and Priya.
Expected Output
AI-generated insight:
"Potential dependency conflict detected between Rahul and Priya. Both employees are waiting for inputs from each other, which may delay authentication integration."
Recommended action:
"Tech Lead should coordinate the API contract between both employees."
Final Dashboard
The Tech Lead sees:
Rahul: In progress.
Priya: In progress.
Dependency: Potential circular dependency.
Blocker: API requirements and documentation.
Recommendation: Coordinate API contract.
This scenario demonstrates voice AI, conversational memory, multi-employee context, reasoning and actionable insights.


12. Success Criteria
The workshop prototype is successful when:
Standly can call an employee using Bolna.
The agent can conduct a natural Scrum conversation.
The system can retrieve call outcomes.
Employee updates are extracted into structured data.
Previous commitments are remembered.
Incomplete commitments are identified.
Related blockers across employees are detected.
The system generates an actionable team insight.
The Tech Lead can view the results in the dashboard.


13. Three-Hour Implementation Plan
Time 
Task 
Expected Output
0–30 min 
Bolna agent setup 
Working Scrum voice agent
30–65 min 
FastAPI + Bolna integration 
Outbound call API
65–95 min 
Webhook and transcript processing 
Structured call results
95–130 min 
Commitment memory and analysis 
Historical progress tracking
130–155 min 
Dependency and blocker detection 
AI team insights
155–175 min 
Basic React dashboard 
Visualized updates
175–180 min 
End-to-end demonstration 
Working prototype
The implementation plan is timeboxed. If integration delays occur, prioritize the complete voice-to-intelligence flow over UI polish.


14. Future Enhancements
Jira integration.
Slack notifications.
AWS Bedrock integration.
Automated calling schedules.
Multilingual voice conversations.
Sprint progress intelligence.
Dependency graph visualization.
Historical trend analysis.
Weekly team reports.
Human-approved escalation workflows.


15. Final Product Positioning
Standly is an AI-powered team accountability and intelligence agent that proactively calls employees, remembers their commitments, understands blockers, detects cross-team dependencies, and gives engineering leaders actionable visibility into team progress.
Standly doesn't just ask what happened yesterday. It understands what is preventing the team from progressing today.
Core value: Less time collecting status. More time solving problems.