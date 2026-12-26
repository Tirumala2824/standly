"use client";

import Link from "next/link";
import type { ReactNode } from "react";
import { useMemo } from "react";
import { useUrlFilters } from "@/lib/useUrlFilters";

export type FilterPillItem = {
  id: string;
  label: ReactNode;
  pressed?: boolean;
  onToggle?: () => void;
  href?: string;
  value?: string;
  count?: number;
  leading?: ReactNode;
};

type UrlSyncOptions = {
  /** When set, pills automatically read/write this URL query parameter via `useUrlFilters`. */
  paramKey?: string;
  /** Default value for `paramKey` (defaults to `"all"`). */
  defaultValue?: string;
};

type FieldsetGroupProps = UrlSyncOptions & {
  as: "fieldset";
  legend: ReactNode;
  items: FilterPillItem[];
  className?: string;
};

type ToolbarGroupProps = UrlSyncOptions & {
  as?: "group";
  items: FilterPillItem[];
  className?: string;
} & (
  | { label: string; labelledBy?: never }
  | { labelledBy: string; label?: never }
);

export type FilterPillGroupProps = FieldsetGroupProps | ToolbarGroupProps;

function renderPillBody(item: FilterPillItem) {
  return (
    <>
      {item.leading}
      {item.label}
      {item.count !== undefined ? (
        <>
          {" "}
          <span className="filter-count">{item.count}</span>
        </>
      ) : null}
    </>
  );
}

function UrlSyncedFilterPills({
  items,
  paramKey,
  defaultValue = "all",
}: {
  items: FilterPillItem[];
  paramKey: string;
  defaultValue?: string;
}) {
  const defaults = useMemo(() => ({ [paramKey]: defaultValue }), [paramKey, defaultValue]);
  const { filters, toggleFilter, setFilter } = useUrlFilters(defaults);
  const activeValue = filters[paramKey] ?? defaultValue;

  return (
    <>
      {items.map((item) => {
        const targetValue = item.value ?? item.id;
        const isPressed = item.pressed ?? activeValue === targetValue;

        if (item.href) {
          return (
            <Link
              key={item.id}
              href={item.href}
              className={`filter-pill${isPressed ? " active" : ""}`}
              aria-current={isPressed ? "true" : undefined}
            >
              {renderPillBody(item)}
            </Link>
          );
        }

        const handleClick = () => {
          if (item.onToggle) {
            item.onToggle();
          } else if (targetValue === defaultValue) {
            setFilter(paramKey, defaultValue);
          } else {
            toggleFilter(paramKey, targetValue);
          }
        };

        return (
          <button
            key={item.id}
            type="button"
            className={`filter-pill${isPressed ? " active" : ""}`}
            aria-pressed={isPressed}
            onClick={handleClick}
          >
            {renderPillBody(item)}
          </button>
        );
      })}
    </>
  );
}

function ControlledFilterPills({ items }: { items: FilterPillItem[] }) {
  return (
    <>
      {items.map((item) => {
        const isPressed = Boolean(item.pressed);
        if (item.href) {
          return (
            <Link
              key={item.id}
              href={item.href}
              className={`filter-pill${isPressed ? " active" : ""}`}
              aria-current={isPressed ? "true" : undefined}
            >
              {renderPillBody(item)}
            </Link>
          );
        }
        return (
          <button
            key={item.id}
            type="button"
            className={`filter-pill${isPressed ? " active" : ""}`}
            aria-pressed={isPressed}
            onClick={item.onToggle}
          >
            {renderPillBody(item)}
          </button>
        );
      })}
    </>
  );
}

export default function FilterPillGroup(props: FilterPillGroupProps) {
  const pills = props.paramKey ? (
    <UrlSyncedFilterPills
      items={props.items}
      paramKey={props.paramKey}
      defaultValue={props.defaultValue}
    />
  ) : (
    <ControlledFilterPills items={props.items} />
  );

  if (props.as === "fieldset") {
    return (
      <fieldset className={props.className ? `field-group ${props.className}` : "field-group"}>
        <legend className="field-group-label">{props.legend}</legend>
        <div className="filter-pills">{pills}</div>
      </fieldset>
    );
  }

  return (
    <div
      role="group"
      aria-label={props.label}
      aria-labelledby={props.labelledBy}
      className={props.className ? `filter-pills ${props.className}` : "filter-pills"}
    >
      {pills}
    </div>
  );
}
