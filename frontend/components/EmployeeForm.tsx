"use client";

import { useRouter } from "next/navigation";
import { useId, useRef, useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import {
  downloadCsvTemplate,
  EMPLOYEE_CSV_TEMPLATE,
  MAX_CSV_IMPORT_ROWS,
  parseEmployeesCsv,
} from "@/lib/csv";
import type { BulkEmployeeImportResponse, BulkEmployeeImportRow } from "@/lib/types";
import StatusMessage, { type StatusMessageValue } from "./StatusMessage";
import { Tag } from "./Tags";

type EmployeeField = "name" | "phone" | "role" | "start" | "end";

function inferEmployeeErrorFields(text: string): Set<EmployeeField> {
  const lower = text.toLowerCase();
  const fields = new Set<EmployeeField>();
  if (lower.includes("name")) fields.add("name");
  if (lower.includes("phone")) fields.add("phone");
  if (lower.includes("role")) fields.add("role");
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

export default function EmployeeForm() {
  const router = useRouter();
  const statusId = useId();
  const fileInputId = useId();
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [pending, start] = useTransition();
  const [msg, setMsg] = useState<StatusMessageValue | null>(null);
  const [invalidFields, setInvalidFields] = useState<Set<EmployeeField>>(() => new Set());

  const [csvBusy, setCsvBusy] = useState(false);
  const [csvFileName, setCsvFileName] = useState<string | null>(null);
  const [csvRows, setCsvRows] = useState<BulkEmployeeImportRow[]>([]);
  const [csvPreview, setCsvPreview] = useState<BulkEmployeeImportResponse | null>(null);
  const [csvMsg, setCsvMsg] = useState<StatusMessageValue | null>(null);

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
        router.refresh();
      } else {
        const err = errorText(res.data, "Request failed");
        setInvalidFields(inferEmployeeErrorFields(err));
        setMsg({ kind: "err", text: err });
      }
    });
  }

  function resetCsvState() {
    setCsvFileName(null);
    setCsvRows([]);
    setCsvPreview(null);
    if (fileInputRef.current) fileInputRef.current.value = "";
  }

  async function onCsvFileChange(ev: React.ChangeEvent<HTMLInputElement>) {
    const file = ev.target.files?.[0];
    if (!file) return;
    setCsvMsg(null);
    setCsvPreview(null);
    setCsvFileName(file.name);

    const text = await file.text();
    const { rows, parseError } = parseEmployeesCsv(text);
    if (parseError) {
      setCsvRows([]);
      setCsvMsg({ kind: "err", text: parseError });
      return;
    }

    setCsvRows(rows);
    setCsvBusy(true);
    try {
      const res = await postJSON<BulkEmployeeImportResponse>(
        "/api/employees/import",
        { dry_run: true, rows },
        { timeoutMs: 60_000 },
      );
      if (!res.ok) {
        setCsvMsg({ kind: "err", text: errorText(res.data, "Dry-run validation failed") });
        return;
      }
      const preview = res.data as BulkEmployeeImportResponse;
      setCsvPreview(preview);
      if (preview.invalid_count > 0) {
        setCsvMsg({
          kind: "err",
          text: `${preview.invalid_count} row${preview.invalid_count === 1 ? "" : "s"} failed validation. Fix the CSV and re-upload before importing.`,
        });
      } else {
        setCsvMsg({
          kind: "ok",
          text: `Dry-run passed: ${preview.valid_count} engineer${preview.valid_count === 1 ? "" : "s"} ready to import.`,
        });
      }
    } finally {
      setCsvBusy(false);
    }
  }

  async function onCsvCommit() {
    if (!csvPreview || csvPreview.invalid_count > 0 || csvRows.length === 0) return;
    setCsvBusy(true);
    setCsvMsg(null);
    try {
      const res = await postJSON<BulkEmployeeImportResponse>(
        "/api/employees/import",
        { dry_run: false, rows: csvRows },
        { timeoutMs: 60_000 },
      );
      if (!res.ok) {
        const maybeBody = res.data as Partial<BulkEmployeeImportResponse>;
        if (Array.isArray(maybeBody.rows)) {
          setCsvPreview(maybeBody as BulkEmployeeImportResponse);
        }
        setCsvMsg({
          kind: "err",
          text: errorText(res.data, "Import failed; zero records were written."),
        });
        return;
      }
      const committed = res.data as BulkEmployeeImportResponse;
      setCsvMsg({
        kind: "ok",
        text: `Imported ${committed.created_count} engineer${committed.created_count === 1 ? "" : "s"} in one transaction.`,
      });
      resetCsvState();
      router.refresh();
    } finally {
      setCsvBusy(false);
    }
  }

  const fieldErrorProps = (field: EmployeeField) =>
    invalidFields.has(field)
      ? { "aria-invalid": true as const, "aria-describedby": statusId }
      : {};

  return (
    <div className="stack-lg">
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

      <div className="csv-import-box">
        <div className="csv-import-head">
          <div>
            <h3>Bulk import engineers via CSV</h3>
            <p className="panel-sub" style={{ marginTop: 4, marginBottom: 0 }}>
              Upload up to {MAX_CSV_IMPORT_ROWS} rows. Consent defaults to <code className="mono">false</code> and
              calling window defaults to <code className="mono">10:00–18:00</code> (<code className="mono">Asia/Kolkata</code>).
            </p>
          </div>
          <div className="csv-import-controls">
            <button
              type="button"
              className="btn-ghost btn-sm"
              onClick={() => downloadCsvTemplate("standly-employees-template.csv", EMPLOYEE_CSV_TEMPLATE)}
            >
              Download CSV template
            </button>
            <button
              type="button"
              className="btn-ghost btn-sm"
              disabled={csvBusy}
              onClick={() => fileInputRef.current?.click()}
            >
              {csvBusy ? "Validating…" : csvFileName ? "Choose another CSV" : "Upload CSV"}
            </button>
            <input
              ref={fileInputRef}
              id={fileInputId}
              type="file"
              accept=".csv,text/csv"
              aria-label="Upload engineers CSV"
              hidden
              disabled={csvBusy}
              onChange={(ev) => void onCsvFileChange(ev)}
            />
          </div>
        </div>

        <StatusMessage message={csvMsg} />

        {csvPreview ? (
          <div className="csv-preview">
            <div className="csv-preview-bar">
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <span className="mono" style={{ fontSize: 12 }}>
                  {csvFileName}
                </span>
                <Tag tone="pos">{csvPreview.valid_count} valid</Tag>
                {csvPreview.invalid_count > 0 ? (
                  <Tag tone="neg">{csvPreview.invalid_count} invalid</Tag>
                ) : null}
              </div>
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <button
                  type="button"
                  className="btn-ink btn-sm"
                  disabled={csvBusy || csvPreview.invalid_count > 0 || csvPreview.valid_count === 0}
                  onClick={() => void onCsvCommit()}
                >
                  {csvBusy
                    ? "Importing…"
                    : `Import ${csvPreview.valid_count} engineer${csvPreview.valid_count === 1 ? "" : "s"}`}
                </button>
                <button
                  type="button"
                  className="btn-ghost btn-sm"
                  disabled={csvBusy}
                  onClick={() => {
                    resetCsvState();
                    setCsvMsg(null);
                  }}
                >
                  Clear
                </button>
              </div>
            </div>

            <div className="csv-table-wrap">
              <table className="csv-preview-table">
                <thead>
                  <tr>
                    <th>Row</th>
                    <th>Name</th>
                    <th>Phone</th>
                    <th>Role</th>
                    <th>Consent</th>
                    <th>Window</th>
                    <th>Status</th>
                  </tr>
                </thead>
                <tbody>
                  {csvPreview.rows.map((r) => (
                    <tr key={`${r.row}-${r.phone}`} data-invalid={!r.valid ? "true" : undefined}>
                      <td className="mono">{r.row}</td>
                      <td>{r.name || "—"}</td>
                      <td className="mono">{r.phone || "—"}</td>
                      <td>{r.role || "—"}</td>
                      <td className="mono">{r.consent ? "true" : "false"}</td>
                      <td className="mono">
                        {r.calling_window_start}–{r.calling_window_end} ({r.timezone})
                      </td>
                      <td>
                        {r.valid ? (
                          <Tag tone="pos">Valid</Tag>
                        ) : (
                          <ul className="csv-err-list">
                            {r.errors.map((e, i) => (
                              <li key={i}>
                                <span className="mono">{e.field}</span>: {e.message}
                              </li>
                            ))}
                          </ul>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        ) : null}
      </div>
    </div>
  );
}
