import { Notice } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";

import type { QuestionGroup } from "./choice-model";
import { OptionLegend } from "./OptionLegend";
import { isPictureType, kindOf } from "./registry";

export function GroupHeader({ group }: { group: QuestionGroup }) {
  const { t } = useTranslation("room");
  const select = kindOf(group.type) === "select";
  return (
    <section className="room-group" data-group={group.position}>
      <h3 className="room-group__heading">
        {t("groupHeading", { from: group.first_question, to: group.last_question })}
      </h3>
      {group.instruction === "" ? null : (
        <p className="room-group__instruction">{group.instruction}</p>
      )}
      {select && group.shared_text !== undefined && group.shared_text !== "" ? (
        <p className="room-group__text">{group.shared_text}</p>
      ) : null}
      {isPictureType(group.type) ? <Notice kind="info">{t("picture.missing")}</Notice> : null}
      {select ? <OptionLegend options={group.options ?? []} /> : null}
    </section>
  );
}
