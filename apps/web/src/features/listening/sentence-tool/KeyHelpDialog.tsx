import { Dialog } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

const KEYS = [
  "toggle",
  "back",
  "forward",
  "previous",
  "next",
  "repeat",
  "setA",
  "setB",
  "slower",
  "faster",
  "help",
] as const;

const SHOWN: Record<(typeof KEYS)[number], string> = {
  toggle: "Space",
  back: "←",
  forward: "→",
  previous: "↑",
  next: "↓",
  repeat: "R",
  setA: "A",
  setB: "B",
  slower: "[",
  faster: "]",
  help: "?",
};

export function KeyHelpDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation("listening");
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("tool.keys.title")}
      description={t("tool.keys.lead")}
      closeLabel={t("tool.keys.close")}
    >
      <dl className="tool-keys">
        {KEYS.map((key) => (
          <div key={key} className="tool-keys__row">
            <dt>
              <kbd>{SHOWN[key]}</kbd>
            </dt>
            <dd>{t(`tool.keys.${key}`)}</dd>
          </div>
        ))}
      </dl>
    </Dialog>
  );
}
