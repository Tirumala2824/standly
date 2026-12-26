"use client";

import Link from "next/link";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useId, useState, useTransition } from "react";
import { formatStatusLabel } from "./StatusTag";

export interface SelectFilterConfig {
  param: string;
  label: string;
  options: { value: string; label: string }[];
  current: string;
}

export interface PillFilterConfig {
  param: string;
  label: string;
  options: { value: string; label: string }[];
  current: string;
}

export default function VerdoFilterBar({
  searchPlaceholder,
  currentQuery,
  selects = [],
  pills,
  resultCount,
  totalCount,
  entityLabel,
}: {
  searchPlaceholder: string;
  currentQuery: string;
  selects?: SelectFilterConfig[];
  pills?: PillFilterConfig;
  resultCount: number;
  totalCount: number;
  entityLabel: string;
}) {
  const router = useRouter();
  const pathname = usePathname() ?? "/";
  const searchParams = useSearchParams();
  const [isPending, startTransition] = useTransition();
  const [queryText, setQueryText] = useState(currentQuery);
  const searchId = useId();

  function updateParam(key: string, value: string) {
    const next = new URLSearchParams(searchParams?.toString() ?? "");
    const cleaned = value.trim();
    if (!cleaned || cleaned === "all") {
      next.delete(key);
    } else {
      next.set(key, cleaned);
    }
    const qs = next.toString();
    const target = qs ? `${pathname}?${qs}` : pathname;
    startTransition(() => {
      router.replace(target, { scroll: false });
    });
  }

  function handleSearchSubmit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    updateParam("q", queryText);
  }

  const hasActiveFilters =
    Boolean(currentQuery) ||
    selects.some((s) => s.current && s.current !== "all") ||
    Boolean(pills && pills.current && pills.current !== "all");

  return (
    <section className="verdo-filter-bar" aria-label={`Filter ${entityLabel}`}>
      <form className="verdo-filter-row" onSubmit={handleSearchSubmit} role="search">
        <div className="verdo-filter-controls">
          <div className="verdo-field verdo-field-search">
            <label htmlFor={searchId}>Search {entityLabel}</label>
            <input
              id={searchId}
              name="q"
              type="search"
              value={queryText}
              onChange={(e) => {
                setQueryText(e.target.value);
                if (e.target.value === "") {
                  updateParam("q", "");
                }
              }}
              placeholder={searchPlaceholder}
            />
          </div>

          {selects.map((sel) => {
            const fieldId = `${searchId}-${sel.param}`;
            return (
              <div key={sel.param} className="verdo-field">
                <label htmlFor={fieldId}>{sel.label}</label>
                <select
                  id={fieldId}
                  name={sel.param}
                  value={sel.current || "all"}
                  onChange={(e) => updateParam(sel.param, e.target.value)}
                >
                  <option value="all">All {sel.label.toLowerCase()}</option>
                  {sel.options.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            );
          })}
        </div>

        <div className="form-actions">
          <button type="submit" className="btn-ghost btn-sm" disabled={isPending}>
            Apply
          </button>
          {hasActiveFilters ? (
            <Link
              href={pathname}
              className="btn-ghost btn-sm"
              onClick={() => setQueryText("")}
            >
              Reset filters
            </Link>
          ) : null}
        </div>
      </form>

      {pills ? (
        <div
          className="verdo-pills-group"
          role="group"
          aria-label={`Filter by ${pills.label.toLowerCase()}`}
        >
          <button
            type="button"
            className={`verdo-pill${!pills.current || pills.current === "all" ? " active" : ""}`}
            aria-pressed={!pills.current || pills.current === "all"}
            onClick={() => updateParam(pills.param, "all")}
          >
            All
          </button>
          {pills.options.map((opt) => {
            const active = pills.current === opt.value;
            return (
              <button
                key={opt.value}
                type="button"
                className={`verdo-pill${active ? " active" : ""}`}
                aria-pressed={active}
                onClick={() => updateParam(pills.param, opt.value)}
              >
                {opt.label || formatStatusLabel(opt.value)}
              </button>
            );
          })}
        </div>
      ) : null}

      <div className="verdo-filter-summary">
        <span role="status" aria-live="polite" aria-atomic="true">
          Showing {resultCount} of {totalCount} {entityLabel}
          {isPending ? " (updating)" : ""}
        </span>
        {hasActiveFilters ? <span className="mono">URL-synced view</span> : null}
      </div>
    </section>
  );
}
