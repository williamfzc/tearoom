// Open Task asks and their owner reply controls.
// Reuses the shared DecisionCard and submits answers via task_note.
import type { BotSummary, TaskDetail, TaskSummary } from "../../ipc/types";
import { idempotency, transport } from "../../ipc/transport";
import { DecisionCard } from "../../components/DecisionCard";
import type { TaskLinkProps } from "../../components/RichText";

type DecisionTask = Pick<TaskSummary, "id" | "openAsks"> | Pick<TaskDetail, "id" | "openAsks">;
export function TaskDecisions({ task, bots, links, mutate }: {
  task: DecisionTask;
  bots: BotSummary[];
  links?: TaskLinkProps;
  mutate(operation: () => Promise<unknown>): Promise<boolean>;
}) {
  if (!task.openAsks.length) return null;
  return (
    <div className="task-decisions">
      {task.openAsks.map((ask) => {
        const asker = bots.find((bot) => bot.id === ask.author || bot.name === ask.author);
        const authorLabel = ask.author === "owner" ? "You" : `@${asker?.name || ask.author}`;
        return (
          <DecisionCard
            key={ask.seq}
            seq={ask.seq}
            authorLabel={authorLabel}
            question={ask.text}
            options={ask.options || []}
            questions={ask.questions}
            policyRequest={Boolean(ask.policy_request)}
            links={links}
            onSubmit={(text) => mutate(() => transport.taskNote({
              task: task.id,
              text,
              to: asker ? [asker.id] : undefined,
              replyTo: ask.seq,
              idempotencyKey: idempotency(`ask-${ask.seq}`),
            }))}
            onSkip={() => mutate(() => transport.taskNote({
              task: task.id,
              text: "Skipped",
              replyTo: ask.seq,
              quiet: true,
              askAction: "skip",
              idempotencyKey: idempotency(`ask-skip-${ask.seq}`),
            }))}
          />
        );
      })}
    </div>
  );
}
