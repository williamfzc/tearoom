// Shared Needs-you decision card for Bot Direct Chat and Task Side Peek.
// Uses explicit option selection or free-text input before submitting a reply.
import { useState, type FormEvent } from "react";
import { Icon } from "./Icon";
import { RichText, type TaskLinkProps } from "./RichText";

export interface DecisionCardProps {
  seq: number;
  authorLabel: string;
  question: string;
  options: string[];
  links?: TaskLinkProps;
  onSubmit: (answer: string) => Promise<boolean>;
}

export function DecisionCard({ seq, authorLabel, question, options, links, onSubmit }: DecisionCardProps) {
  const [selected, setSelected] = useState("");
  const [custom, setCustom] = useState("");
  const [busy, setBusy] = useState(false);

  const isCustom = selected === "__other__" || options.length === 0;
  const answer = isCustom ? custom.trim() : selected;

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!answer || busy) return;
    setBusy(true);
    const ok = await onSubmit(answer);
    setBusy(!ok);
  };

  return (
    <section className="decision-card" data-seq={seq} data-ask-seq={seq}>
      <div className="decision-head">
        <span className="live-dot is-needs" aria-hidden="true" />
        <span className="decision-author">{authorLabel}</span>
        <span className="decision-tag">Needs your answer</span>
      </div>
      {question && <RichText className="decision-question" text={question} {...links} />}
      <form className="decision-form" onSubmit={(event) => void submit(event)}>
        {options.length > 0 && (
          <div className="decision-options">
            {options.map((option) => (
              <label className="decision-option" key={option}>
                <input
                  type="radio"
                  name={`ask-${seq}`}
                  value={option}
                  checked={selected === option}
                  onChange={() => setSelected(option)}
                />
                <span>{option}</span>
              </label>
            ))}
            <label className="decision-option">
              <input
                type="radio"
                name={`ask-${seq}`}
                value="__other__"
                checked={selected === "__other__"}
                onChange={() => setSelected("__other__")}
              />
              <span>Other…</span>
            </label>
          </div>
        )}
        {isCustom && (
          <input
            className="text-input decision-other"
            aria-label="Custom decision reply"
            placeholder={options.length ? "Other reply…" : "Write a reply…"}
            value={custom}
            onChange={(event) => setCustom(event.target.value)}
          />
        )}
        <div className="decision-actions">
          <button className="primary" type="submit" disabled={busy || !answer}>
            {busy ? (
              <span className="inline-loading is-button">
                <Icon name="spinner" size={13} className="spin-icon" />
                Sending…
              </span>
            ) : "Send reply"}
          </button>
        </div>
      </form>
    </section>
  );
}
