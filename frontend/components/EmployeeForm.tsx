"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { postJSON } from "@/lib/api";

export default function EmployeeForm() {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    const f = new FormData(form);
    const body = {
      name: String(f.get("name") ?? "").trim(),
      phone: String(f.get("phone") ?? "").trim(),
      role: String(f.get("role") ?? "").trim() || null,
      consent: f.get("consent") === "on",
      calling_window_start: String(f.get("start") || "10:00"),
      calling_window_end: String(f.get("end") || "18:00"),
    };
    start(async () => {
      const res = await postJSON("/api/employees", body);
      if (res.ok) {
        setMsg({ kind: "ok", text: `Added ${body.name}` });
        form.reset();
        router.refresh();
      } else {
        setMsg({ kind: "err", text: (res.data as { detail?: string }).detail ?? "Could not add employee" });
      }
    });
  }

  return (
    <form className="form-grid" onSubmit={onSubmit}>
      <label className="field-label">
        Name
        <input name="name" required placeholder="Priya Reddy" />
      </label>
      <label className="field-label">
        Phone (E.164)
        <input name="phone" required placeholder="+91..." />
      </label>
      <label className="field-label">
        Role
        <input name="role" placeholder="Frontend Developer" />
      </label>
      <label className="field-label">
        Window start
        <input name="start" type="time" defaultValue="10:00" />
      </label>
      <label className="field-label">
        Window end
        <input name="end" type="time" defaultValue="18:00" />
      </label>
      <label className="checkbox-label">
        <input name="consent" type="checkbox" /> Consent to calls
      </label>
      <div>
        <button type="submit" className="btn-primary" disabled={pending}>
          {pending ? "Adding…" : "Add employee"}
        </button>
        {msg && <div className={`msg ${msg.kind}`}>{msg.text}</div>}
      </div>
    </form>
  );
}
