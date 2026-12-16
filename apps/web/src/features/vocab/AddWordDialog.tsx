import { Dialog } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import { AddWordForm } from "./AddWordForm";
import "./vocab.css";

export function AddWordDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation("vocab");
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("add.title")}
      description={t("add.description")}
      closeLabel={t("close")}
    >
      <AddWordForm
        onLeave={() => {
          onOpenChange(false);
        }}
      />
    </Dialog>
  );
}
