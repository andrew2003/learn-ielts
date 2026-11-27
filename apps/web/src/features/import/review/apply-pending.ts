import type { PreviewQuestion, SectionOp, SectionPreview } from "../../../api/content";

function withAnswer(question: PreviewQuestion, accepted: string[]): PreviewQuestion {
  return {
    ...question,
    answers: {
      ...question.answers,
      user: { accepted },
      effective: { source: "user", accepted, group: question.answers.effective?.group ?? null },
    },
  };
}

/** What the section looks like once the unsent ops have reached the server. Audio ops change the plan only; the server's answer brings that. */
export function applyPending(section: SectionPreview, ops: readonly SectionOp[]): SectionPreview {
  if (ops.length === 0) {
    return section;
  }
  let questions = section.questions;
  let warnings = section.warnings;
  for (const op of ops) {
    if (op.op === "set_answer") {
      questions = questions.map((question) =>
        question.number === op.question ? withAnswer(question, op.accepted) : question,
      );
    } else if (op.op === "clear_flag") {
      questions = questions.map((question) =>
        question.number === op.question
          ? { ...question, flags: (question.flags ?? []).filter((flag) => flag !== op.flag) }
          : question,
      );
      warnings = warnings.filter(
        (warning) => !(warning.question === op.question && warning.code === op.flag),
      );
    } else if (op.op === "dismiss_hint") {
      warnings = warnings.filter(
        (warning) => !(warning.part === op.part && warning.code === op.code),
      );
    }
  }
  return { ...section, questions, warnings };
}
