"use client";

import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useCallback, useMemo } from "react";

export type FilterDefaults = Record<string, string>;

export type UrlFiltersResult<T extends FilterDefaults> = {
  filters: T;
  setFilter: <K extends keyof T & string>(key: K, value: string) => void;
  setFilters: (patch: Partial<Record<keyof T & string, string>>) => void;
  toggleFilter: <K extends keyof T & string>(key: K, value: string) => void;
  resetFilters: () => void;
  buildHref: (patch: Partial<Record<keyof T & string, string>>) => string;
  hasActiveFilters: boolean;
};

function applyPatch<T extends FilterDefaults>(
  currentParams: URLSearchParams,
  defaults: T,
  patch: Partial<Record<keyof T & string, string>>,
): URLSearchParams {
  const next = new URLSearchParams(currentParams.toString());
  for (const [key, rawValue] of Object.entries(patch)) {
    const fallback = defaults[key] ?? "";
    const value = rawValue ?? "";
    if (!value || value === fallback) {
      next.delete(key);
    } else {
      next.set(key, value);
    }
  }
  return next;
}

/**
 * Shared Next.js App Router hook that reads and writes filter state in URL query parameters
 * via `useSearchParams`, `usePathname`, and `router.replace` without full page reloads.
 */
export function useUrlFilters<T extends FilterDefaults>(defaults: T): UrlFiltersResult<T> {
  const router = useRouter();
  const pathname = usePathname() ?? "/";
  const searchParams = useSearchParams();
  const searchKey = searchParams.toString();

  const filters = useMemo(() => {
    const params = new URLSearchParams(searchKey);
    const out = { ...defaults } as Record<string, string>;
    for (const key of Object.keys(defaults)) {
      const value = params.get(key);
      out[key] = value !== null && value !== "" ? value : defaults[key];
    }
    return out as T;
  }, [defaults, searchKey]);

  const hasActiveFilters = useMemo(() => {
    for (const key of Object.keys(defaults)) {
      if (filters[key] !== defaults[key]) return true;
    }
    return false;
  }, [defaults, filters]);

  const buildHref = useCallback(
    (patch: Partial<Record<keyof T & string, string>>) => {
      const next = applyPatch(new URLSearchParams(searchKey), defaults, patch);
      const qs = next.toString();
      return qs ? `${pathname}?${qs}` : pathname;
    },
    [defaults, pathname, searchKey],
  );

  const setFilters = useCallback(
    (patch: Partial<Record<keyof T & string, string>>) => {
      const href = buildHref(patch);
      router.replace(href, { scroll: false });
    },
    [buildHref, router],
  );

  const setFilter = useCallback(
    <K extends keyof T & string>(key: K, value: string) => {
      setFilters({ [key]: value } as Partial<Record<keyof T & string, string>>);
    },
    [setFilters],
  );

  const toggleFilter = useCallback(
    <K extends keyof T & string>(key: K, value: string) => {
      const nextValue = filters[key] === value ? defaults[key] : value;
      setFilter(key, nextValue);
    },
    [defaults, filters, setFilter],
  );

  const resetFilters = useCallback(() => {
    const clearPatch: Partial<Record<keyof T & string, string>> = {};
    for (const key of Object.keys(defaults) as (keyof T & string)[]) {
      clearPatch[key] = defaults[key];
    }
    setFilters(clearPatch);
  }, [defaults, setFilters]);

  return {
    filters,
    setFilter,
    setFilters,
    toggleFilter,
    resetFilters,
    buildHref,
    hasActiveFilters,
  };
}
