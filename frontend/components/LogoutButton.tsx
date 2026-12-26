"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import { errorText, postJSON } from "@/lib/api";

export default function LogoutButton() {
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  return (
    <span className="logout-control">
      <button
        type="button"
        className="text-btn"
        disabled={busy}
        onClick={async () => {
          setBusy(true);
          setError(null);
          try {
            const res = await postJSON("/api/auth/logout");
            if (res.ok || res.status === 401 || res.status === 403) {
              router.push("/login");
              router.refresh();
              return;
            }
            setError(errorText(res.data, "Could not sign out. Please try again."));
          } catch {
            setError("Could not sign out. Please try again.");
          } finally {
            setBusy(false);
          }
        }}
      >
        {busy ? "Signing out…" : "Sign out"}
      </button>
      {error ? (
        <span className="logout-error" role="alert">
          {error}
        </span>
      ) : null}
    </span>
  );
}
