import type { ReactNode } from "react";

export default function OperationalLayout({ children }: { children: ReactNode }) {
  return <div className="ops-shell">{children}</div>;
}
