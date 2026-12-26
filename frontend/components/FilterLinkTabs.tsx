import Link from "next/link";
import type { ReactNode } from "react";

export type FilterLinkTabItem = {
  id: string;
  href: string;
  label: ReactNode;
  active: boolean;
  count?: number;
};

export type FilterLinkTabsProps = {
  label: string;
  items: FilterLinkTabItem[];
  className?: string;
};

export default function FilterLinkTabs({ label, items, className }: FilterLinkTabsProps) {
  return (
    <nav className={className ? `tabs-row ${className}` : "tabs-row"} aria-label={label}>
      {items.map((item) => (
        <Link
          key={item.id}
          href={item.href}
          className={`filter-pill${item.active ? " active" : ""}`}
          aria-current={item.active ? "page" : undefined}
        >
          {item.label}
          {item.count !== undefined ? (
            <>
              {" "}
              <span className="filter-count">{item.count}</span>
            </>
          ) : null}
        </Link>
      ))}
    </nav>
  );
}
