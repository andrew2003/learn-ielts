import { Badge, Button, EmptyState } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useSearchParams } from "react-router";

import { ExamStart } from "../../library/ExamStart";
import { PracticeStart } from "../../library/PracticeStart";
import {
  filterGroups,
  hidesEmptySections,
  isFiltering,
  NO_FILTERS,
  readFilters,
  writeFilters,
} from "../practice/filters";
import type { PracticeFilters } from "../practice/filters";
import { PracticeFilterBar } from "../practice/PracticeFilterBar";
import { SectionGroups } from "../practice/SectionGroups";
import { dictationPath, sentenceToolPath, shadowingPath } from "../routes";
import { SectionsView } from "./SectionsView";
import type { ListeningSections } from "./use-listening-sections";

export function LearnTab({ data }: { data: ListeningSections }) {
  const { t } = useTranslation("listening");
  return (
    <SectionsView data={data} hint={t("page.learnHint")}>
      {(section) => (
        <nav aria-label={t("page.tools", { title: section.title })} className="listening-links">
          <Link to={sentenceToolPath(section.sectionId)}>{t("page.toSentence")}</Link>
          <Link to={dictationPath(section.sectionId)}>{t("page.toDictation")}</Link>
          <Link to={shadowingPath(section.sectionId)}>{t("page.toShadowing")}</Link>
        </nav>
      )}
    </SectionsView>
  );
}

export function PracticeTab({ data }: { data: ListeningSections }) {
  const { t } = useTranslation("listening");
  const [params, setParams] = useSearchParams();
  const filters = readFilters(params);
  const visible = data.sections
    .map((section) => ({ section, groups: filterGroups(section.groups, filters) }))
    .filter((entry) => !hidesEmptySections(filters) || entry.groups.length > 0);
  const shown: ListeningSections = { ...data, sections: visible.map((entry) => entry.section) };
  const groupsOf = new Map(visible.map((entry) => [entry.section.sectionId, entry.groups]));
  const change = (next: PracticeFilters) => {
    setParams(writeFilters(next), { replace: true });
  };
  return (
    <>
      <PracticeFilterBar filters={filters} onChange={change} />
      <SectionsView
        data={shown}
        empty={
          isFiltering(filters) ? (
            <EmptyState
              message={t("practice.noMatch")}
              action={
                <Button
                  onClick={() => {
                    change(NO_FILTERS);
                  }}
                >
                  {t("practice.clear")}
                </Button>
              }
            />
          ) : undefined
        }
      >
        {(section) => (
          <>
            <p>
              <Badge tone={section.complete ? "success" : "warning"}>
                {section.complete ? t("page.complete") : t("page.incomplete")}
              </Badge>
            </p>
            <PracticeStart
              sectionId={section.sectionId}
              lockReasons={section.examAllowed ? [] : reasonsOf(section.reasons)}
            />
            <SectionGroups
              sectionId={section.sectionId}
              title={section.title}
              groups={groupsOf.get(section.sectionId) ?? []}
            />
          </>
        )}
      </SectionsView>
    </>
  );
}

export function ExamTab({ data }: { data: ListeningSections }) {
  const { t } = useTranslation("listening");
  return (
    <SectionsView data={data}>
      {(section) => (
        <>
          <p>
            <Badge tone={section.complete ? "success" : "warning"}>
              {section.complete ? t("page.complete") : t("page.incomplete")}
            </Badge>
          </p>
          <ExamStart
            sectionId={section.sectionId}
            skill={`listening-${section.sectionId}`}
            lockReasons={section.examAllowed ? [] : reasonsOf(section.reasons)}
          />
        </>
      )}
    </SectionsView>
  );
}

function reasonsOf(reasons: string[]): string[] {
  return reasons.length > 0 ? reasons : ["UNKNOWN"];
}

export function HistoryTab() {
  const { t } = useTranslation("listening");
  const navigate = useNavigate();
  return (
    <>
      <p>
        <Badge>{t("history.badge")}</Badge>
      </p>
      <EmptyState
        message={t("history.soon")}
        action={
          <Button
            onClick={() => {
              void navigate("/library");
            }}
          >
            {t("history.toLibrary")}
          </Button>
        }
      />
    </>
  );
}
