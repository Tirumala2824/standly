"use server";

import { revalidatePath } from "next/cache";
import { submitApprovalDecision } from "@/lib/data";

export interface ApprovalActionResult {
  ok: boolean;
  message: string;
  auditId?: string;
}

export async function decideApprovalAction(
  approvalId: string,
  decision: "approved" | "held",
  note: string,
): Promise<ApprovalActionResult> {
  const result = submitApprovalDecision({
    approvalId,
    decision,
    note,
  });

  if (!result) {
    return {
      ok: false,
      message: `Approval record ${approvalId} could not be found.`,
    };
  }

  revalidatePath("/");
  revalidatePath("/approvals");
  revalidatePath("/audit");
  revalidatePath("/retirements");

  return {
    ok: true,
    auditId: result.auditEntry.id,
    message: `${result.approval.id} (${result.approval.targetId}) marked ${decision}. Audit entry ${result.auditEntry.id} appended.`,
  };
}
