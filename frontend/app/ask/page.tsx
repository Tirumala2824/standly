import type { Metadata } from "next";
import AskDeskClient from "@/components/verdo/AskDeskClient";
import { answerDeskQuestion, readParam } from "@/lib/data";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Ask Desk",
};

export default async function AskPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  const params = await searchParams;
  const q = readParam(params, "q");
  const answer = answerDeskQuestion(q);

  return (
    <div className="stack-lg">
      <header className="verdo-head">
        <div className="verdo-head-main">
          <span className="verdo-eyebrow">GROUNDED DESK LOOKUP</span>
          <h1>Ask Verdo</h1>
          <p className="verdo-lede">
            Query emissions inventories, credit batches, B2B orders, retirements, MRV rounds, and pending approvals. Every answer cites source evidence records from the desk ledger.
          </p>
        </div>
      </header>

      <AskDeskClient answer={answer} />
    </div>
  );
}
