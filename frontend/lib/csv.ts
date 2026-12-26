import type { BulkAccountImportRow, BulkEmployeeImportRow } from "./types";

export const MAX_CSV_IMPORT_ROWS = 200;

export const EMPLOYEE_CSV_TEMPLATE = [
  "name,phone,role,consent,calling_window_start,calling_window_end,timezone,language",
  "Priya Nair,+919876543210,Staff Engineer · Platform,false,10:00,18:00,Asia/Kolkata,en",
  "Arjun Mehta,+919876543211,Backend Engineer · Core,false,10:00,18:00,Asia/Kolkata,en",
].join("\n") + "\n";

export const ACCOUNT_CSV_TEMPLATE = [
  "name,email,title,team,role_id,passcode",
  "Priya Nair,priya.nair@company.com,Staff Engineer,Platform Engineering,team,ChangeMe123!",
  "Arjun Mehta,arjun.mehta@company.com,Tech Lead,Core Engineering,team_lead,ChangeMe456!",
].join("\n") + "\n";

export type ParsedCsvRow = {
  rowNumber: number;
  values: Record<string, string>;
};

export type ParsedCsvResult = {
  headers: string[];
  rows: ParsedCsvRow[];
};

function parseCsvRecords(input: string): Array<{ lineNumber: number; fields: string[] }> {
  const text = input.replace(/^\uFEFF/, "");
  const records: Array<{ lineNumber: number; fields: string[] }> = [];
  let fields: string[] = [];
  let current = "";
  let inQuotes = false;
  let lineNumber = 1;
  let recordStartLine = 1;

  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (inQuotes) {
      if (ch === '"') {
        if (text[i + 1] === '"') {
          current += '"';
          i++;
        } else {
          inQuotes = false;
        }
      } else {
        if (ch === "\n") lineNumber++;
        current += ch;
      }
      continue;
    }

    if (ch === '"') {
      inQuotes = true;
    } else if (ch === ",") {
      fields.push(current);
      current = "";
    } else if (ch === "\r" || ch === "\n") {
      if (ch === "\r" && text[i + 1] === "\n") i++;
      fields.push(current);
      if (fields.some((f) => f.trim().length > 0)) {
        records.push({ lineNumber: recordStartLine, fields });
      }
      fields = [];
      current = "";
      lineNumber++;
      recordStartLine = lineNumber;
    } else {
      current += ch;
    }
  }

  if (current.length > 0 || fields.length > 0) {
    fields.push(current);
    if (fields.some((f) => f.trim().length > 0)) {
      records.push({ lineNumber: recordStartLine, fields });
    }
  }

  return records;
}

export function parseCsv(text: string): ParsedCsvResult {
  const records = parseCsvRecords(text);
  if (records.length === 0) {
    return { headers: [], rows: [] };
  }
  const headers = records[0].fields.map((h) => h.trim().toLowerCase().replace(/\s+/g, "_"));
  const rows: ParsedCsvRow[] = records.slice(1).map((rec) => {
    const values: Record<string, string> = {};
    headers.forEach((h, idx) => {
      if (h) values[h] = (rec.fields[idx] ?? "").trim();
    });
    return { rowNumber: rec.lineNumber, values };
  });
  return { headers, rows };
}

export function parseEmployeesCsv(text: string): {
  rows: BulkEmployeeImportRow[];
  parseError: string | null;
} {
  const { headers, rows } = parseCsv(text);
  if (headers.length === 0 || rows.length === 0) {
    return { rows: [], parseError: "CSV file must contain a header row and at least one engineer row." };
  }
  if (!headers.includes("name") || !headers.includes("phone")) {
    return { rows: [], parseError: "CSV header must include at least 'name' and 'phone' columns." };
  }
  if (rows.length > MAX_CSV_IMPORT_ROWS) {
    return {
      rows: [],
      parseError: `CSV upload is limited to ${MAX_CSV_IMPORT_ROWS} rows (file contains ${rows.length} rows).`,
    };
  }

  const parsed: BulkEmployeeImportRow[] = [];
  for (const r of rows) {
    const rawConsent = (r.values.consent ?? "").trim().toLowerCase();
    if (rawConsent !== "" && rawConsent !== "true" && rawConsent !== "false") {
      return {
        rows: [],
        parseError: `Row ${r.rowNumber}: consent must be 'true' or 'false' (or left blank to default to false).`,
      };
    }
    const rawTeamId = (r.values.team_id ?? "").trim();
    const teamId = rawTeamId ? Number.parseInt(rawTeamId, 10) : 1;
    parsed.push({
      row_number: r.rowNumber,
      name: r.values.name ?? "",
      phone: r.values.phone ?? "",
      role: r.values.role || null,
      team_id: Number.isNaN(teamId) ? 0 : teamId,
      consent: rawConsent === "true",
      calling_window_start: r.values.calling_window_start || "10:00",
      calling_window_end: r.values.calling_window_end || "18:00",
      timezone: r.values.timezone || "Asia/Kolkata",
      language: r.values.language || "en",
    });
  }
  return { rows: parsed, parseError: null };
}

export function parseAccountsCsv(
  text: string,
  defaultRoleId: string,
): {
  rows: BulkAccountImportRow[];
  parseError: string | null;
} {
  const { headers, rows } = parseCsv(text);
  if (headers.length === 0 || rows.length === 0) {
    return { rows: [], parseError: "CSV file must contain a header row and at least one account row." };
  }
  if (!headers.includes("name") || !headers.includes("email") || !headers.includes("passcode")) {
    return {
      rows: [],
      parseError: "CSV header must include 'name', 'email', 'title', and 'passcode' columns.",
    };
  }
  if (rows.length > MAX_CSV_IMPORT_ROWS) {
    return {
      rows: [],
      parseError: `CSV upload is limited to ${MAX_CSV_IMPORT_ROWS} rows (file contains ${rows.length} rows).`,
    };
  }

  const parsed: BulkAccountImportRow[] = rows.map((r) => ({
    rowNumber: r.rowNumber,
    name: r.values.name ?? "",
    email: r.values.email ?? "",
    title: r.values.title ?? "",
    team: r.values.team ?? "",
    roleId: r.values.role_id || r.values.roleid || r.values.role || defaultRoleId,
    passcode: r.values.passcode ?? "",
  }));
  return { rows: parsed, parseError: null };
}

export function downloadCsvTemplate(filename: string, content: string): void {
  const blob = new Blob([content], { type: "text/csv;charset=utf-8;" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}
