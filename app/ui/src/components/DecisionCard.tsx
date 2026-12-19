// Shared Needs-you decision card for Bot Direct Chat and Task Side Peek.
// Supports structured options (label, description, recommended), multi-question
// cards, number-key quick select, and an explicit Other… free-text escape hatch.
import { useState, type FormEvent, type KeyboardEvent } from "react";
import type { AskOption, AskQuestion } from "../ipc/types";
import { Icon } from "./Icon";
import { RichText, type TaskLinkProps } from "./RichText";

interface NormalizedOption {
  label: string;
  description?: string;
  recommended: boolean;
}

interface NormalizedQuestion {
  question: string;
  options: NormalizedOption[];
}

interface DraftAnswer {
  selected: string;
  custom: string;
}

export interface DecisionCardProps {
  seq: number;
  authorLabel: string;
  question: string;
  options?: AskOption[];
  questions?: AskQuestion[];
  policyRequest?: boolean;
  links?: TaskLinkProps;
  hideHeader?: boolean;
  onSubmit: (answer: string) => Promise<boolean>;
  onSkip?: () => Promise<boolean>;
}

function normalizeOptions(raw?: AskOption[]): NormalizedOption[] {
  if (!Array.isArray(raw)) return [];
  const out: NormalizedOption[] = [];
  for (const item of raw) {
    if (typeof item === "string") {
      const label = item.trim();
      if (label) out.push({ label, recommended: false });
    } else if (item && typeof item === "object" && typeof item.label === "string") {
      const label = item.label.trim();
      if (!label) continue;
      const description = typeof item.description === "string" && item.description.trim()
        ? item.description.trim()
        : undefined;
      out.push({ label, description, recommended: item.recommended === true });
    }
  }
  return out;
}

function normalizeQuestions(question: string, options?: AskOption[], questions?: AskQuestion[]): NormalizedQuestion[] {
  if (Array.isArray(questions) && questions.length > 0) {
    const valid = questions
      .filter((item) => item && typeof item.question === "string" && item.question.trim())
      .map((item) => ({
        question: item.question.trim(),
        options: normalizeOptions(item.options),
      }));
    if (valid.length > 0) return valid;
  }
  return [{ question, options: normalizeOptions(options) }];
}

function resolveAnswer(item: NormalizedQuestion, draft?: DraftAnswer): string {
  const selected = draft?.selected ?? "";
  const custom = draft?.custom ?? "";
  const isCustom = selected === "__other__" || item.options.length === 0;
  return isCustom ? custom.trim() : selected;
}

export function DecisionCard({
  seq,
  authorLabel,
  question,
  options,
  questions,
  policyRequest = false,
  links,
  hideHeader = false,
  onSubmit,
  onSkip,
}: DecisionCardProps) {
  const items = normalizeQuestions(question, options, questions);
  const multi = items.length > 1;
  const [step, setStep] = useState(0);
  const [drafts, setDrafts] = useState<Record<number, DraftAnswer>>({});
  const [busy, setBusy] = useState(false);
  const [submitError, setSubmitError] = useState("");

  const activeIndex = Math.min(step, items.length - 1);
  const active = items[activeIndex] ?? items[0]!;
  const draft = drafts[activeIndex] ?? { selected: "", custom: "" };
  const isCustom = draft.selected === "__other__" || active.options.length === 0;
  const currentAnswer = resolveAnswer(active, draft);
  const answeredCount = items.filter((item, idx) => Boolean(resolveAnswer(item, drafts[idx]))).length;
  const allAnswered = answeredCount === items.length;

  const updateDraft = (patch: Partial<DraftAnswer>) => {
    setSubmitError("");
    setDrafts((prev) => ({
      ...prev,
      [activeIndex]: { selected: prev[activeIndex]?.selected ?? "", custom: prev[activeIndex]?.custom ?? "", ...patch },
    }));
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (busy || event.metaKey || event.ctrlKey || event.altKey) return;
    const target = event.target as HTMLElement | null;
    if (target && (target.tagName === "TEXTAREA" || (target.tagName === "INPUT" && (target as HTMLInputElement).type === "text"))) {
      return;
    }
    const digit = Number.parseInt(event.key, 10);
    const chosen = digit >= 1 ? active.options[digit - 1] : undefined;
    if (chosen) {
      event.preventDefault();
      updateDraft({ selected: chosen.label });
    }
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (multi && !allAnswered) {
      if (currentAnswer && activeIndex < items.length - 1) setStep(activeIndex + 1);
      return;
    }
    const formatted = multi
      ? items.map((item, idx) => `${idx + 1}. ${item.question}: ${resolveAnswer(item, drafts[idx])}`).join("\n")
      : currentAnswer;
    if (!formatted) return;
    setSubmitError("");
    setBusy(true);
    try {
      const ok = await onSubmit(formatted);
      if (!ok) setSubmitError("Could not send reply. Please try again.");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : String(error) || "Could not send reply.");
    } finally {
      setBusy(false);
    }
  };

  const skip = async () => {
    if (busy || !onSkip) return;
    setSubmitError("");
    setBusy(true);
    try {
      const ok = await onSkip();
      if (!ok) setSubmitError("Could not skip this question. Please try again.");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : String(error) || "Could not skip this question.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className={`decision-card${hideHeader ? " is-docked" : ""}`} data-seq={hideHeader ? undefined : seq} data-ask-seq={seq} onKeyDown={handleKeyDown}>
      {!hideHeader && (
        <div className="decision-head">
          <span className="live-dot is-needs" aria-hidden="true" />
          <span className="decision-author">{authorLabel}</span>
          <span className="decision-tag">{policyRequest ? "Policy request" : "Needs your answer"}</span>
          {multi && <span className="decision-progress">{activeIndex + 1} / {items.length}</span>}
        </div>
      )}
      {multi && question && <RichText className="decision-intro" text={question} {...links} />}
      {multi && (
        <div className="decision-steps" role="tablist" aria-label="Decision questions">
          {items.map((item, idx) => {
            const done = Boolean(resolveAnswer(item, drafts[idx]));
            return (
              <button
                key={`${idx}-${item.question}`}
                type="button"
                role="tab"
                aria-selected={idx === activeIndex}
                className={`decision-step-pill${idx === activeIndex ? " is-active" : ""}${done ? " is-done" : ""}`}
                onClick={() => setStep(idx)}
              >
                {idx + 1}
              </button>
            );
          })}
          {hideHeader && <span className="decision-progress">{activeIndex + 1} / {items.length}</span>}
        </div>
      )}
      {active.question && <RichText className="decision-question" text={active.question} {...links} />}
      <form className="decision-form" onSubmit={(event) => void submit(event)}>
        {active.options.length > 0 && (
          <div className="decision-options">
            {active.options.map((option, idx) => (
              <label
                className={`decision-option${option.recommended ? " is-recommended" : ""}`}
                key={option.label}
              >
                <input
                  type="radio"
                  name={`ask-${seq}-${activeIndex}`}
                  value={option.label}
                  checked={draft.selected === option.label}
                  onChange={() => updateDraft({ selected: option.label })}
                />
                <span className="decision-option-body">
                  <span className="decision-option-head">
                    <span className="decision-option-label">{option.label}</span>
                    {option.recommended && <span className="decision-recommended">Recommended</span>}
                    {idx < 9 && <kbd className="decision-option-key" aria-hidden="true">{idx + 1}</kbd>}
                  </span>
                  {option.description && <span className="decision-option-desc">{option.description}</span>}
                </span>
              </label>
            ))}
            <label className="decision-option">
              <input
                type="radio"
                name={`ask-${seq}-${activeIndex}`}
                value="__other__"
                checked={draft.selected === "__other__"}
                onChange={() => updateDraft({ selected: "__other__" })}
              />
              <span className="decision-option-label">Other…</span>
            </label>
          </div>
        )}
        {isCustom && (
          <input
            className="text-input decision-other"
            aria-label="Custom decision reply"
            placeholder={active.options.length ? "Other reply…" : "Write a reply…"}
            value={draft.custom}
            onChange={(event) => updateDraft({ custom: event.target.value })}
          />
        )}
        {submitError && <p className="error decision-error" role="alert">{submitError}</p>}
        <div className="decision-actions">
          {onSkip && (
            <button type="button" className="ghost" disabled={busy} onClick={() => void skip()}>
              Skip
            </button>
          )}
          {multi && activeIndex > 0 && (
            <button type="button" className="ghost" disabled={busy} onClick={() => setStep(activeIndex - 1)}>
              Back
            </button>
          )}
          {multi && activeIndex < items.length - 1 && !allAnswered ? (
            <button type="button" className="primary" disabled={busy || !currentAnswer} onClick={() => setStep(activeIndex + 1)}>
              Next
            </button>
          ) : (
            <button className="primary" type="submit" disabled={busy || !allAnswered}>
              {busy ? (
                <span className="inline-loading is-button">
                  <Icon name="spinner" size={13} className="spin-icon" />
                  Sending…
                </span>
              ) : "Send reply"}
            </button>
          )}
        </div>
      </form>
    </section>
  );
}
