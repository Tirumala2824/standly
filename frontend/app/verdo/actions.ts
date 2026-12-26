"use server";

import { revalidatePath } from "next/cache";
import { decideApproval, resetLedger } from "@/lib/data";

export async function submitApprovalDecisionAction(formData: FormData): Promise<void> {
  const approvalId = String(formData.get("approvalId") ?? "").trim();
  const rawDecision = String(formData.get("decision") ?? "").trim();
  const actorId = String(formData.get("actorId") ?? "").trim() || undefined;
  const note = String(formData.get("note") ?? "").trim() || undefined;

  if (!approvalId || (rawDecision !== "approved" && rawDecision !== "rejected")) {
    return;
  }

  await decideApproval({
    approvalId,
    decision: rawDecision,
    actorId,
    note,
  });

  revalidatePath("/verdo");
}

export async function resetVerdoLedgerAction(): Promise<void> {
  resetLedger();
  revalidatePath("/verdo");
}
