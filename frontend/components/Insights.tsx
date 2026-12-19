import type { Insight } from "@/lib/types";

const KIND_LABEL: Record<Insight["kind"], string> = {
  circular_dependency: "Circular dependency",
  one_way_dependency: "Possible dependency",
  recurring_blocker: "Recurring blocker",
  delayed_commitment: "Delayed commitment",
};

export default function Insights({ insights }: { insights: Insight[] }) {
  if (insights.length === 0) {
    return <div className="empty">No insights for this day. Nothing needs Tech Lead attention.</div>;
  }
  return (
    <>
      {insights.map((i) => (
        <article key={i.id} className={`insight ${i.severity}`}>
          <div>
            <span className={`badge${i.status === "uncertain" ? " uncertain" : ""}`}>{KIND_LABEL[i.kind]}</span>
            <span className="badge">{i.status}</span>
            <strong>{i.title}</strong>
          </div>
          <p style={{ margin: "6px 0", fontSize: 14 }}>{i.body}</p>
          <div style={{ fontSize: 12, color: "var(--muted)" }}>Evidence</div>
          <ul className="evidence">
            {i.evidence.map((e, idx) => (
              <li key={`${e.update_id}-${idx}`}>
                Update #{e.update_id} · {e.employee} · {e.update_date}: &ldquo;{e.quote}&rdquo;
              </li>
            ))}
          </ul>
          <div className="action">Recommended: {i.recommended_action}</div>
        </article>
      ))}
    </>
  );
}
