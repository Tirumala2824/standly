"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";
import { postJSON } from "@/lib/api";

export default function VerifyButton({ commitmentId }: { commitmentId: number }) {
  const router = useRouter();
  const [pending, start] = useTransition();
  const [error, setError] = useState<string | null>(null);

  return (
    <>
      <button
        type="button"
        className="btn-ghost"
        style={{ padding: "5px 10px", fontSize: 11 }}
        disabled={pending}
        onClick={() =>
          start(async () => {
            setError(null);
            const res = await postJSON(`/api/commitments/${commitmentId}/verify`);
            if (!res.ok) setError("Failed");
            router.refresh();
          })
        }
      >
        {pending ? "Saving…" : "Verify"}
      </button>
      {error && <div className="msg err">{error}</div>}
    </>
  );
}
