"use client";

import type { ReactNode } from "react";

export type FilterPillItem = {
  id: string;
  label: ReactNode;
  pressed: boolean;
  onToggle: () => void;
  count?: number;
  leading?: ReactNode;
};

type FieldsetGroupProps = {
  as: "fieldset";
  legend: ReactNode;
  items: FilterPillItem[];
  className?: string;
};

type ToolbarGroupProps = {
  as?: "group";
  items: FilterPillItem[];
  className?: string;
} & (
  | { label: string; labelledBy?: never }
  | { labelledBy: string; label?: never }
);

export type FilterPillGroupProps = FieldsetGroupProps | ToolbarGroupProps;

export default function FilterPillGroup(props: FilterPillGroupProps) {
  const buttons = props.items.map((item) => (
    <button
      key={item.id}
      type="button"
      className={`filter-pill${item.pressed ? " active" : ""}`}
      aria-pressed={item.pressed}
      onClick={item.onToggle}
    >
      {item.leading}
      {item.label}
      {item.count !== undefined ? (
        <>
          {" "}
          <span className="filter-count">{item.count}</span>
        </>
      ) : null}
    </button>
  ));

  if (props.as === "fieldset") {
    return (
      <fieldset className={props.className ? `field-group ${props.className}` : "field-group"}>
        <legend className="field-group-label">{props.legend}</legend>
        <div className="filter-pills">{buttons}</div>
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
      {buttons}
    </div>
  );
}
