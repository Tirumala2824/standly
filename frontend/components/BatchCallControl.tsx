"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useMemo, useState, useTransition } from "react";
import { errorText, postJSON } from "@/lib/api";
import type {
  BatchCallInitiateResponse,
  BatchCallPreviewResponse,
  BatchCallRequest,
} from "@/lib/types";

export type DirectoryOnlySkip = {
  id: string;
  name: string;
  team?: string;
  reason: string;
};

type SingleCallResult = {
  call_id: number;
  status: string;
  source: string;
  execution_id: string;
};

type RetryState =
  | { kind: "ok"; callId: number; isSimulated: boolean; status: string }
  | { kind: "err"; message: string };

/**
 * Human-triggered batch call workflow:
 * 1) Preview server-side eligibility (RBAC scope, consent, skip_date, active/completed today, calling window).
 * 2) Confirm to initiate calls with bounded server-side concurrency and per-person result summary.
 */
export default function BatchCallControl({
  label = "Call all eligible",
  team,
  employeeIds,
  directoryOnlySkipped = [],
  disabled = false,
  summaryText,
}: {
  label?: string;
  team?: string;
  employeeIds?: number[];
  directoryOnlySkipped?: DirectoryOnlySkip[];
  disabled?: boolean;
  summaryText?: string;
}) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [phase, setPhase] = useState<"preview" | "initiate" | null>(null);
  const [previewState, setPreviewState] = useState<{
    scopeKey: string;
    data: BatchCallPreviewResponse;
  } | null>(null);
  const [result, setResult] = useState<BatchCallInitiateResponse | null>(null);
  const [errorState, setErrorState] = useState<{ scopeKey: string; message: string } | null>(null);
  const [retryingId, setRetryingId] = useState<number | null>(null);
  const [retryMap, setRetryMap] = useState<Record<number, RetryState>>({});

  const scopeKey = useMemo(
    () => JSON.stringify({ team: team ?? null, employeeIds: employeeIds ?? null }),
    [team, employeeIds]
  );

  // Derive active preview/error for the current scope so filter changes never leave stale previews.
  const preview = previewState?.scopeKey === scopeKey ? previewState.data : null;
  const error = errorState?.scopeKey === scopeKey ? errorState.message : null;

  const buildPayload = (): BatchCallRequest => {
    const payload: BatchCallRequest = {};
    if (team) payload.team = team;
    if (employeeIds !== undefined) payload.employee_ids = employeeIds;
    return payload;
  };

  const handlePreview = () => {
    const currentScope = scopeKey;
    setPhase("preview");
    start(async () => {
      setErrorState(null);
      setResult(null);
      setRetryMap({});
      const res = await postJSON<BatchCallPreviewResponse>("/api/calls/batch/preview", buildPayload());
      if (res.ok) {
        setPreviewState({ scopeKey: currentScope, data: res.data as BatchCallPreviewResponse });
      } else {
        setPreviewState(null);
        setErrorState({
          scopeKey: currentScope,
          message: errorText(res.data, "Could not preview batch call eligibility"),
        });
      }
      setPhase(null);
    });
  };

  const handleConfirm = () => {
    const currentScope = scopeKey;
    setPhase("initiate");
    start(async () => {
      setErrorState(null);
      const res = await postJSON<BatchCallInitiateResponse>("/api/calls/batch/initiate", buildPayload());
      if (res.ok) {
        setResult(res.data as BatchCallInitiateResponse);
        setPreviewState(null);
        router.refresh();
      } else {
        setErrorState({
          scopeKey: currentScope,
          message: errorText(res.data, "Batch call initiation failed"),
        });
      }
      setPhase(null);
    });
  };

  const handleRetrySingle = async (employeeId: number) => {
    setRetryingId(employeeId);
    const res = await postJSON<SingleCallResult>("/api/calls/initiate", { employee_id: employeeId });
    if (res.ok) {
      const data = res.data as SingleCallResult;
      setRetryMap((prev) => ({
        ...prev,
        [employeeId]: {
          kind: "ok",
          callId: data.call_id,
          isSimulated: data.source !== "live",
          status: data.status,
        },
      }));
      router.refresh();
    } else {
      setRetryMap((prev) => ({
        ...prev,
        [employeeId]: {
          kind: "err",
          message: errorText(res.data, "Retry failed"),
        },
      }));
    }
    setRetryingId(null);
  };

  const totalPreviewSkipped = (preview?.skipped.length ?? 0) + directoryOnlySkipped.length;
  const totalResultSkipped = (result?.skipped.length ?? 0) + directoryOnlySkipped.length;

  return (
    <div className="batch-control">
      <div className="batch-trigger-row">
        {summaryText ? <span className="batch-scope-note">{summaryText}</span> : null}
        <button
          type="button"
          className="btn-ink btn-sm"
          disabled={disabled || pending}
          onClick={handlePreview}
        >
          {pending && phase === "preview" ? "Checking eligibility…" : label}
        </button>
      </div>

      {error ? (
        <div className="msg err" role="alert">
          {error}
        </div>
      ) : null}

      {preview ? (
        <div className="batch-panel" role="region" aria-label="Batch call eligibility preview">
          <div className="batch-panel-head">
            <div>
              <strong className="batch-panel-title">Eligibility preview</strong>
              <span className="batch-panel-counts">
                {preview.eligible.length} eligible · {totalPreviewSkipped} skipped
              </span>
            </div>
            <span
              className="source-badge"
              data-source={preview.is_simulated ? "simulated" : "live"}
            >
              {preview.is_simulated ? "simulated" : "live"}
            </span>
          </div>

          {preview.is_simulated ? (
            <p className="batch-banner" data-tone="simulated">
              Simulated mode: every call in this batch will be recorded locally as{" "}
              <strong>simulated</strong> and will never contact Bolna AI.
            </p>
          ) : null}

          <div className="batch-group">
            <span className="batch-group-title">
              Will call ({preview.eligible.length})
            </span>
            {preview.eligible.length === 0 ? (
              <p className="explain" style={{ marginTop: 4 }}>
                No engineers are currently eligible to call in this view.
              </p>
            ) : (
              <ul className="batch-list">
                {preview.eligible.map((c) => (
                  <li key={c.employee_id} className="batch-item">
                    <span>
                      <strong>{c.employee_name}</strong>
                      {c.team ? <span className="batch-meta"> · {c.team}</span> : null}
                    </span>
                    <span className="batch-meta mono">
                      {c.calling_window} ({c.timezone})
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>

          {totalPreviewSkipped > 0 ? (
            <div className="batch-group">
              <span className="batch-group-title">
                Will skip ({totalPreviewSkipped})
              </span>
              <ul className="batch-list">
                {preview.skipped.map((s) => (
                  <li key={`${s.employee_id}-${s.reason_code}`} className="batch-item">
                    <span>
                      <strong>{s.employee_name}</strong>
                      {s.team ? <span className="batch-meta"> · {s.team}</span> : null}
                    </span>
                    <span className="batch-reason">{s.reason}</span>
                  </li>
                ))}
                {directoryOnlySkipped.map((d) => (
                  <li key={`dir-${d.id}`} className="batch-item">
                    <span>
                      <strong>{d.name}</strong>
                      {d.team ? <span className="batch-meta"> · {d.team}</span> : null}
                    </span>
                    <span className="batch-reason">{d.reason}</span>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}

          <div className="side-actions">
            <button
              type="button"
              className="btn-ink btn-sm"
              disabled={pending || preview.eligible.length === 0}
              onClick={handleConfirm}
            >
              {pending && phase === "initiate"
                ? "Starting calls…"
                : preview.is_simulated
                  ? `Confirm & simulate ${preview.eligible.length} call${preview.eligible.length === 1 ? "" : "s"}`
                  : `Confirm & call ${preview.eligible.length} eligible`}
            </button>
            <button
              type="button"
              className="btn-ghost btn-sm"
              disabled={pending}
              onClick={() => setPreviewState(null)}
            >
              Cancel
            </button>
          </div>
        </div>
      ) : null}

      {result ? (
        <div className="batch-panel" role="status" aria-live="polite">
          <div className="batch-panel-head">
            <div>
              <strong className="batch-panel-title">Batch call summary</strong>
              <span className="batch-panel-counts">
                {result.initiated.length} initiated · {totalResultSkipped} skipped · {result.failed.length} failed
              </span>
            </div>
            <div className="batch-head-right">
              <span
                className="source-badge"
                data-source={result.is_simulated ? "simulated" : "live"}
              >
                {result.is_simulated ? "simulated" : "live"}
              </span>
              <button
                type="button"
                className="text-btn"
                onClick={() => setResult(null)}
              >
                Dismiss
              </button>
            </div>
          </div>

          {result.is_simulated ? (
            <p className="batch-banner" data-tone="simulated">
              All initiated calls in this batch are <strong>simulated</strong>. Bolna AI was not contacted.
            </p>
          ) : null}

          {result.initiated.length > 0 ? (
            <div className="batch-group">
              <span className="batch-group-title" data-tone="pos">
                Initiated ({result.initiated.length})
              </span>
              <ul className="batch-list">
                {result.initiated.map((item) => (
                  <li key={item.call_id} className="batch-item">
                    <span>
                      <strong>{item.employee_name}</strong>
                      <span className="batch-meta"> · {item.status}</span>
                    </span>
                    <span className="batch-item-right">
                      <span
                        className="source-badge"
                        data-source={item.is_simulated ? "simulated" : "live"}
                      >
                        {item.is_simulated ? "simulated" : "live"}
                      </span>
                      <Link href={`/calls/${item.call_id}`}>Call #{item.call_id}</Link>
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}

          {totalResultSkipped > 0 ? (
            <div className="batch-group">
              <span className="batch-group-title">
                Skipped ({totalResultSkipped})
              </span>
              <ul className="batch-list">
                {result.skipped.map((s) => (
                  <li key={`${s.employee_id}-${s.reason_code}`} className="batch-item">
                    <strong>{s.employee_name}</strong>
                    <span className="batch-reason">{s.reason}</span>
                  </li>
                ))}
                {directoryOnlySkipped.map((d) => (
                  <li key={`res-dir-${d.id}`} className="batch-item">
                    <strong>{d.name}</strong>
                    <span className="batch-reason">{d.reason}</span>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}

          {result.failed.length > 0 ? (
            <div className="batch-group">
              <span className="batch-group-title" data-tone="neg">
                Failed ({result.failed.length})
              </span>
              <ul className="batch-list">
                {result.failed.map((f) => {
                  const retry = retryMap[f.employee_id];
                  return (
                    <li key={f.employee_id} className="batch-item batch-item-failed">
                      <div>
                        <strong>{f.employee_name}</strong>
                        <span className="batch-reason" data-tone="neg">
                          {retry?.kind === "err" ? retry.message : f.error}
                        </span>
                      </div>
                      {retry?.kind === "ok" ? (
                        <span className="batch-item-right">
                          <span
                            className="source-badge"
                            data-source={retry.isSimulated ? "simulated" : "live"}
                          >
                            {retry.isSimulated ? "simulated" : "live"}
                          </span>
                          <Link href={`/calls/${retry.callId}`}>Retried #{retry.callId}</Link>
                        </span>
                      ) : (
                        <button
                          type="button"
                          className="btn-ghost btn-sm"
                          disabled={retryingId === f.employee_id}
                          onClick={() => handleRetrySingle(f.employee_id)}
                        >
                          {retryingId === f.employee_id ? "Retrying…" : "Retry"}
                        </button>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
