"use client";

import { useRouter } from "next/navigation";
import { useId, useMemo, useState, useSyncExternalStore, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import {
  DEFAULT_TIMEZONE,
  LANGUAGE_OPTIONS,
  detectBrowserTimezone,
  getTimezoneOptions,
} from "@/lib/timezones";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";

type EmployeeField = "name" | "phone" | "role" | "start" | "end" | "timezone" | "language";

const emptySubscribe = () => () => {};

function inferEmployeeErrorFields(text: string): Set<EmployeeField> {
  const lower = text.toLowerCase();
  const fields = new Set<EmployeeField>();
  if (lower.includes("name")) fields.add("name");
  if (lower.includes("phone")) fields.add("phone");
  if (lower.includes("role")) fields.add("role");
  if (lower.includes("timezone")) fields.add("timezone");
  if (lower.includes("language")) fields.add("language");
  if (lower.includes("window") || lower.includes("start") || lower.includes("end") || (lower.includes("time") && !lower.includes("timezone"))) {
    fields.add("start");
    fields.add("end");
  }
  if (fields.size === 0) {
    fields.add("name");
    fields.add("phone");
  }
  return fields;
}

export default function EmployeeForm() {
  const router = useRouter();
  const statusId = useId();
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);
  const [invalidFields, setInvalidFields] = useState<Set<EmployeeField>>(() => new Set());
  const browserTimezone = useSyncExternalStore(
    emptySubscribe,
    detectBrowserTimezone,
    () => DEFAULT_TIMEZONE
  );
  const [timezoneOverride, setTimezoneOverride] = useState<string | null>(null);
  const [language, setLanguage] = useState<string>("en");
  const timezone = timezoneOverride ?? browserTimezone;
  const timezoneOptions = useMemo(
    () => getTimezoneOptions([timezone]),
    [timezone]
  );

  function clearFieldError(field: EmployeeField) {
    setInvalidFields((prev) => {
      if (!prev.has(field)) return prev;
      const next = new Set(prev);
      next.delete(field);
      return next;
    });
  }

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
      timezone: String(f.get("timezone") || timezone).trim(),
      language: String(f.get("language") || language).trim(),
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
        setMsg({ kind: "ok", text: `Added ${body.name}` });
        form.reset();
        setTimezoneOverride(null);
        setLanguage("en");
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
      <label className="field-label">
        Name
        <input
          name="name"
          required
          autoComplete="name"
          onChange={() => clearFieldError("name")}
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
          onChange={() => clearFieldError("role")}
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
      <label className="field-label">
        Timezone
        <select
          name="timezone"
          value={timezone}
          onChange={(e) => {
            setTimezoneOverride(e.target.value);
            clearFieldError("timezone");
          }}
          {...fieldErrorProps("timezone")}
        >
          {timezoneOptions.map((tz) => (
            <option key={tz} value={tz}>
              {tz}
            </option>
          ))}
        </select>
      </label>
      <label className="field-label">
        Language
        <select
          name="language"
          value={language}
          onChange={(e) => {
            setLanguage(e.target.value);
            clearFieldError("language");
          }}
          {...fieldErrorProps("language")}
        >
          {LANGUAGE_OPTIONS.map((opt) => (
            <option key={opt.code} value={opt.code}>
              {opt.label}
            </option>
          ))}
        </select>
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
