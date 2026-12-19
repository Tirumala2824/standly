import Link from "next/link";
import AccessRestricted from "@/components/AccessRestricted";
import CallsExplorer from "@/components/CallsExplorer";
import { getJSON } from "@/lib/api";
import { requireSession } from "@/lib/auth";
import { buildAuthorizedDirectory, hasPermission, loadPolicy } from "@/lib/rbac";
import type { CallRecord, Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export default async function CallsIndexPage() {
  const session = requireSession("/calls");
  const canAll = hasPermission(session.role, "calls:read_all");
  const canOwn = hasPermission(session.role, "calls:read_own");

  if (!canAll && !canOwn) {
    return (
      <AccessRestricted
        roleLabel={session.role.label}
        missingPermission="calls:read_all | calls:read_own"
        resource="Calls"
      />
    );
  }

  const policy = loadPolicy();
  const [calls, employees] = await Promise.all([
    getJSON<CallRecord[]>("/api/calls"),
    getJSON<Employee[]>("/api/employees"),
  ]);

  const dir = buildAuthorizedDirectory(
    policy,
    { name: session.name, team: session.team, roleId: session.roleId },
    employees
  );
  const allowedNames = new Set(dir.visibleUsers.map((u) => u.name.toLowerCase()));

  const visibleCalls = canAll
    ? calls
    : calls.filter((c) => allowedNames.has(c.employee_name.toLowerCase()));
  const hiddenCount = calls.length - visibleCalls.length;

  return (
    <div className="stack-lg">
      <div className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">{visibleCalls.length}/{calls.length} visible</span>
          <span className="sticker" style={{ background: session.role.tone }}>
            {session.role.label}
          </span>
        </div>
        <h1>Calls</h1>
        <p>
          Permission-scoped call outcomes. Open any record to inspect its extracted update and transcript status.
        </p>
      </div>

      {hiddenCount > 0 && (
        <div className="callout-dashed mono" style={{ fontSize: 12 }}>
          {hiddenCount} call record{hiddenCount === 1 ? "" : "s"} hidden — not permitted for role “{session.role.label}” (requires calls:read_all).
        </div>
      )}

      {visibleCalls.length === 0 ? (
        <div className="empty-box">
          0 permitted calls. Open <Link href="/team">Directory</Link>.
        </div>
      ) : (
        <CallsExplorer calls={visibleCalls} />
      )}
    </div>
  );
}
