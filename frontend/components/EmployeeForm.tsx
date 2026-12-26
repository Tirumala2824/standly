"use client";

import { useRouter } from "next/navigation";
import { useId, useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

type EmployeeField = "name" | "phone" | "role" | "start" | "end" | "account_id";

export type UnlinkedAccountOption = {
  id: string;
  name: string;
  email: string;
  title: string;
  team: string;
};

function inferEmployeeErrorFields(text: string): Set<EmployeeField> {
  const lower = text.toLowerCase();
  const fields = new Set<EmployeeField>();
  if (lower.includes("name")) fields.add("name");
  if (lower.includes("phone")) fields.add("phone");
  if (lower.includes("role")) fields.add("role");
  if (lower.includes("account")) fields.add("account_id");
  if (lower.includes("window") || lower.includes("start") || lower.includes("end") || lower.includes("time")) {
    fields.add("start");
    fields.add("end");
  }
  if (fields.size === 0) {
    fields.add("name");
    fields.add("phone");
  }
  return fields;
}

export default function EmployeeForm({
  unlinkedAccounts = [],
}: {
  unlinkedAccounts?: UnlinkedAccountOption[];
}) {
  const router = useRouter();
  const statusId = useId();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);
  const [invalidFields, setInvalidFields] = useState<Set<EmployeeField>>(() => new Set());
  const [selectedAccountId, setSelectedAccountId] = useState("");
  const [nameVal, setNameVal] = useState("");
  const [roleVal, setRoleVal] = useState("");

  function clearFieldError(field: EmployeeField) {
    setInvalidFields((prev) => {
      if (!prev.has(field)) return prev;
      const next = new Set(prev);
      next.delete(field);
      return next;
    });
  }

  function onAccountSelect(accountId: string) {
    setSelectedAccountId(accountId);
    clearFieldError("account_id");
    const acc = unlinkedAccounts.find((a) => a.id === accountId);
    if (acc) {
      if (!nameVal.trim()) setNameVal(acc.name);
      if (!roleVal.trim()) {
        setRoleVal(acc.team ? `${acc.title} · ${acc.team}` : acc.title);
      }
    }
  }

  function onSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const form = e.currentTarget;
    const f = new FormData(form);
    const accountId = String(f.get("account_id") ?? "").trim();
    const body = {
      name: nameVal.trim(),
      phone: String(f.get("phone") ?? "").trim(),
      role: roleVal.trim() || null,
      account_id: accountId || null,
      consent: f.get("consent") === "on",
      calling_window_start: String(f.get("start") || "10:00"),
      calling_window_end: String(f.get("end") || "18:00"),
    };
    if (!body.name) {
      setInvalidFields(new Set(["name"]));
      setMsg({ kind: "err", text: "Name is required" });
      return;
    }
    if (!body.phone) {
      setInvalidFields(new Set(["phone"]));
      setMsg({ kind: "err", text: "Phone is required" });
      return;
    }
    setInvalidFields(new Set());
    setMsg(null);
    start(async () => {
      const res = await postJSON("/api/employees", body);
      if (res.ok) {
        setMsg({
          kind: "ok",
          text: body.account_id ? `Added ${body.name} and linked login account` : `Added ${body.name}`,
        });
        form.reset();
        setSelectedAccountId("");
        setNameVal("");
        setRoleVal("");
        router.refresh();
      } else {
        const err = errorText(res.data, "Request failed");
        setInvalidFields(inferEmployeeErrorFields(err));
        setMsg({ kind: "err", text: err });
      }
    });
  }

  const fieldErrorProps = (field: EmployeeField) =>
    invalidFields.has(field)
      ? { "aria-invalid": true as const, "aria-describedby": statusId }
      : {};

  return (
    <form className="form-grid" onSubmit={onSubmit}>
      {unlinkedAccounts.length > 0 ? (
        <label className="field-label">
          Link login account (optional)
          <select
            name="account_id"
            value={selectedAccountId}
            onChange={(e) => onAccountSelect(e.target.value)}
            {...fieldErrorProps("account_id")}
          >
            <option value="">None (unlinked roster entry)</option>
            {unlinkedAccounts.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name} ({a.email})
              </option>
            ))}
          </select>
        </label>
      ) : null}
      <label className="field-label">
        Name
        <input
          name="name"
          required
          autoComplete="name"
          value={nameVal}
          onChange={(e) => {
            setNameVal(e.target.value);
            clearFieldError("name");
          }}
          {...fieldErrorProps("name")}
        />
      </label>
      <label className="field-label">
        Phone
        <input
          name="phone"
          required
          type="tel"
          autoComplete="tel"
          onChange={() => clearFieldError("phone")}
          {...fieldErrorProps("phone")}
        />
      </label>
      <label className="field-label">
        Role
        <input
          name="role"
          value={roleVal}
          onChange={(e) => {
            setRoleVal(e.target.value);
            clearFieldError("role");
          }}
          {...fieldErrorProps("role")}
        />
      </label>
      <label className="field-label">
        Window start
        <input
          name="start"
          type="time"
          defaultValue="10:00"
          onChange={() => clearFieldError("start")}
          {...fieldErrorProps("start")}
        />
      </label>
      <label className="field-label">
        Window end
        <input
          name="end"
          type="time"
          defaultValue="18:00"
          onChange={() => clearFieldError("end")}
          {...fieldErrorProps("end")}
        />
      </label>
      <label className="check-row">
        <input name="consent" type="checkbox" /> Consent to calls
      </label>
      <div>
        <button type="submit" className="btn-ink" disabled={pending}>
          {pending ? "Saving…" : "Add"}
        </button>
        <StatusMessage id={statusId} message={msg} />
      </div>
    </form>
  );
}
