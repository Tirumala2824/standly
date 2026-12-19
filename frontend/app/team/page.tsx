import TeamRoster from "@/components/TeamRoster";
import EmployeeForm from "@/components/EmployeeForm";
import { getJSON } from "@/lib/api";
import { extractTeams } from "@/lib/brief";
import type { Employee } from "@/lib/types";

export const dynamic = "force-dynamic";

export default async function TeamPage() {
  const employees = await getJSON<Employee[]>("/api/employees");
  const teams = extractTeams(employees);
  const consented = employees.filter((e) => e.consent).length;

  return (
    <div className="stack-lg">
      <div className="hero-panel">
        <div className="context-tags">
          <span className="sticker lime">{employees.length} engineers</span>
          <span className="sticker">{consented} consented</span>
          {teams.length > 0 && <span className="sticker">{teams.length} teams</span>}
        </div>
        <h1>Team</h1>
        <p>
          Manage calling consent, check IST windows, add engineers, or initiate a check-in call.
        </p>
      </div>

      <section className="panel">
        <h2>Add engineer</h2>
        <EmployeeForm />
      </section>

      {employees.length === 0 ? (
        <div className="empty-box">0 engineers registered.</div>
      ) : (
        <TeamRoster employees={employees} />
      )}
    </div>
  );
}
