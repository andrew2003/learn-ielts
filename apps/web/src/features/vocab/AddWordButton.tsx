import { Button, Icon } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { skipToken, useQuery } from "@tanstack/react-query";
import type { Me } from "../../api/client";
import { ME_KEY } from "../../api/session";
import { AddWordDialog } from "./AddWordDialog";

/** "Add a word" from any signed-in page. */
export function AddWordButton() {
  const { t } = useTranslation("vocab");
  // Only reads who is signed in: a public page must not ask the server because of this button.
  const session = useQuery<Me | null>({ queryKey: ME_KEY, queryFn: skipToken });
  const [open, setOpen] = useState(false);
  if (session.data === undefined || session.data === null) {
    return null;
  }
  return (
    <>
      <Button
        variant="secondary"
        aria-label={t("add.button")}
        onClick={() => {
          setOpen(true);
        }}
      >
        <Icon name="add" />
      </Button>
      {open ? <AddWordDialog open onOpenChange={setOpen} /> : null}
    </>
  );
}
