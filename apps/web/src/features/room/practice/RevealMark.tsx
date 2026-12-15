import { Button, Icon } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { RevealPolicy, RevealedQuestion } from "../../../api/practice";
import type { RevealScope } from "./use-reveal";
import { scopeKey } from "./use-reveal";

export interface PracticeView {
  policy: RevealPolicy;
  revealed: Readonly<Record<string, RevealedQuestion>>;
  frozen: ReadonlySet<string>;
  busy: string | null;
  onCheck: (scope: RevealScope) => void;
}

/** Right or wrong, as an icon and a word, never by colour alone. */
export function RevealMark({ item }: { item: RevealedQuestion }) {
  const { t } = useTranslation("room");
  const kind = !item.answered ? "none" : item.correct === true ? "right" : "wrong";
  return (
    <p className={`room-reveal room-reveal--${kind}`} data-number={item.number}>
      <Icon name={kind === "right" ? "success" : kind === "wrong" ? "error" : "info"} size={16} />
      <span>{t(`practice.reveal.${kind}`, { number: item.number })}</span>
    </p>
  );
}

export function CheckButton({
  view,
  scope,
  label,
}: {
  view: PracticeView;
  scope: RevealScope;
  label: string;
}) {
  return (
    <Button
      variant="secondary"
      loading={view.busy === scopeKey(scope)}
      disabled={view.busy !== null}
      onClick={() => {
        view.onCheck(scope);
      }}
    >
      {label}
    </Button>
  );
}
