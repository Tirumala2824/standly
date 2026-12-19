import VerifyButton from "@/components/VerifyButton";
import type { Commitment } from "@/lib/types";

const LABEL: Record<Commitment["effective_status"], string> = {
  open: "Open",
  in_progress: "In progress",
  delayed: "Delayed",
  reported_done: "Reported done",
};

export default function CommitmentsTable({ commitments }: { commitments: Commitment[] }) {
  if (commitments.length === 0) return <div className="empty">No commitments on record.</div>;
  return (
    <table>
      <thead>
        <tr>
          <th>Engineer</th>
          <th>Commitment</th>
          <th>Status</th>
          <th>Blocker</th>
          <th>Verification</th>
        </tr>
      </thead>
      <tbody>
        {commitments.map((c) => (
          <tr key={c.id}>
            <td>{c.employee_name}</td>
            <td>
              {c.description}
              {c.expected_date && <div style={{ color: "var(--muted)", fontSize: 12 }}>due {c.expected_date}</div>}
            </td>
            <td>
              <span className={`pill ${c.effective_status}`}>{LABEL[c.effective_status]}</span>
            </td>
            <td>{c.blocker ?? "—"}</td>
            <td>
              {c.verified ? (
                <span className="pill reported_done">Verified</span>
              ) : c.reported_done ? (
                <VerifyButton commitmentId={c.id} />
              ) : (
                <span style={{ color: "var(--muted)", fontSize: 12 }}>Reported only</span>
              )}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
