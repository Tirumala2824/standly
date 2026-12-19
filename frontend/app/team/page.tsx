import CallButton from "@/components/CallButton";
import EmployeeForm from "@/components/EmployeeForm";
import { getJSON } from "@/lib/api";
import type { Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export default async function TeamPage() {
  const employees = await getJSON<Employee[]>("/api/employees");

  return (
    <>
      <h1>Team &amp; calls</h1>
      <div className="sub">Register engineers, confirm consent, then start a Scrum check-in call.</div>

      <section className="panel" style={{ marginBottom: 20 }}>
        <h2>Add employee</h2>
        <EmployeeForm />
      </section>

      <section className="panel">
        <h2>Engineers ({employees.length})</h2>
        {employees.length === 0 ? (
          <div className="empty">No employees yet. Run the seed script or add one above.</div>
        ) : (
          <table>
            <thead>
              <tr>
                <th>Name</th>
                <th>Role</th>
                <th>Phone</th>
                <th>Consent</th>
                <th>Calling window (IST)</th>
                <th>Call</th>
              </tr>
            </thead>
            <tbody>
              {employees.map((e) => (
                <tr key={e.id}>
                  <td>{e.name}</td>
                  <td>{e.role ?? "—"}</td>
                  <td>{e.phone}</td>
                  <td>{e.consent ? "Yes" : "No"}</td>
                  <td>
                    {e.calling_window_start}–{e.calling_window_end}
                  </td>
                  <td>
                    <CallButton employeeId={e.id} disabled={!e.consent} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>
    </>
  );
}
