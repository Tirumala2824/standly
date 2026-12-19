import type { UpdateRow } from "@/lib/types";

export default function UpdatesTable({ updates }: { updates: UpdateRow[] }) {
  if (updates.length === 0) return <div className="empty">No updates recorded for this day.</div>;
  return (
    <table>
      <thead>
        <tr>
          <th>Engineer</th>
          <th>Yesterday</th>
          <th>Previous commitment</th>
          <th>Today</th>
          <th>Blockers</th>
        </tr>
      </thead>
      <tbody>
        {updates.map((u) => (
          <tr key={u.id}>
            <td>{u.employee_name}</td>
            <td>{u.yesterday_update ?? "—"}</td>
            <td>
              <span className={`pill ${u.previous_commitment_status === "in_progress" ? "in_progress" : ""}`}>
                {u.previous_commitment_status.replace("_", " ")}
              </span>
            </td>
            <td>{u.today_plan ?? "—"}</td>
            <td>
              {u.blockers.length === 0 ? "—" : u.blockers.join(" ")}
              {u.uncertain_dependencies.length > 0 && (
                <div style={{ color: "var(--muted)", fontSize: 12, marginTop: 4 }}>
                  Needs review: {u.uncertain_dependencies.join(" ")}
                </div>
              )}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
