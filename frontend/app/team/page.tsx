import Link from "next/link";
import CallButton from "@/components/CallButton";
import EmployeeForm from "@/components/EmployeeForm";
import { getJSON } from "@/lib/api";
import type { CallRecord, Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export default async function TeamPage() {
  const [employees, calls] = await Promise.all([
    getJSON<Employee[]>("/api/employees"),
    getJSON<CallRecord[]>("/api/calls"),
  ]);

  const recentCalls = calls.slice(0, 12);

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 22 }}>
      <div>
        <h1 className="page-title">Team &amp; calls</h1>
        <p className="page-sub">
          Register engineers, confirm consent, start check-in calls, or open a call record.
        </p>
      </div>

      <section className="panel">
        <h2>Add employee</h2>
        <EmployeeForm />
      </section>

      <section className="panel">
        <h2>Engineers ({employees.length})</h2>
        {employees.length === 0 ? (
          <div className="empty">No employees yet. Run the seed script or add one above.</div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Name</th>
                  <th>Role</th>
                  <th>Phone</th>
                  <th>Consent</th>
                  <th>Calling window (IST)</th>
                  <th>Action</th>
                </tr>
              </thead>
              <tbody>
                {employees.map((e) => (
                  <tr key={e.id}>
                    <td>{e.name}</td>
                    <td>{e.role ?? "—"}</td>
                    <td className="mono">{e.phone}</td>
                    <td>{e.consent ? "Yes" : "No"}</td>
                    <td className="mono">
                      {e.calling_window_start}–{e.calling_window_end}
                    </td>
                    <td>
                      <CallButton employeeId={e.id} disabled={!e.consent} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      <section className="panel">
        <h2>Recent calls ({calls.length} total)</h2>
        {recentCalls.length === 0 ? (
          <div className="empty">No call records yet.</div>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Call</th>
                  <th>Engineer</th>
                  <th>Status</th>
                  <th>Transcript</th>
                  <th>Logged</th>
                </tr>
              </thead>
              <tbody>
                {recentCalls.map((c) => (
                  <tr key={c.id}>
                    <td className="mono">
                      <Link href={`/calls/${c.id}`}>#{c.id}</Link>
                    </td>
                    <td>{c.employee_name}</td>
                    <td className="mono">{c.status}</td>
                    <td>{c.has_transcript ? "Available" : "Structured only"}</td>
                    <td className="mono">{c.created_at}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}
