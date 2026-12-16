import { Badge, Button, ErrorState, LoadingState, Notice } from "@learn-ielts/ui";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { ApiError } from "../../../api/errors";
import type { SuggestedLesson } from "../../../api/learning";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { PracticeStart } from "../../library/PracticeStart";
import { useBadgeTexts } from "../../library/TestRow";
import { ACCENTS } from "../drills/extract";
import type { ListeningSection } from "../page/use-listening-sections";
import { SectionTools } from "../page/SectionTools";
import { useSuggested } from "./use-suggested";
import "./suggested.css";

export function SuggestedCard({ ownSection }: { ownSection: ListeningSection | undefined }) {
  const { t } = useTranslation("listening");
  const online = useOnlineStatus();
  const { query, gaveUp, retry } = useSuggested();
  const { data } = query;
  const [arrived, setArrived] = useState("");
  const before = useRef<{ composing: boolean; ids: Set<string> } | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (data === undefined) {
      return;
    }
    const old = before.current;
    const fresh = data.items.find((item) => old?.ids.has(item.section_id) === false);
    if (old?.composing === true && fresh !== undefined) {
      setArrived(t("suggested.arrived", { title: fresh.title }));
    }
    before.current = {
      composing: data.composing,
      ids: new Set(data.items.map((item) => item.section_id)),
    };
  }, [data, t]);

  const retryButton = (
    <Button
      variant="secondary"
      loading={query.isFetching}
      onClick={() => {
        // The answer can take this button away; the focus must not go with it.
        heading.current?.focus();
        retry();
      }}
    >
      {t("suggested.retry")}
    </Button>
  );
  const failure = () =>
    query.error instanceof ApiError && query.error.status === 503 ? (
      <ErrorState
        kind="fixable"
        title={t("suggested.unavailable")}
        retryLabel={t("page.retry")}
        onRetry={retry}
      />
    ) : (
      <QueryError error={query.error} onRetry={retry} />
    );
  const writing = () => {
    if (data?.composing !== true) {
      return data?.items.length === 0 ? (
        <>
          <p>{t("suggested.none")}</p>
          {retryButton}
        </>
      ) : null;
    }
    if (gaveUp) {
      return (
        <>
          <p>{t("suggested.late")}</p>
          {retryButton}
        </>
      );
    }
    return (
      <>
        <p role="status" className="suggested-writing">
          <span className="ui-button__spinner" aria-hidden="true" />
          {t("suggested.composing")}
        </p>
        {ownSection === undefined ? null : <Meanwhile section={ownSection} />}
      </>
    );
  };

  return (
    <section className="listening-block" aria-labelledby="suggested-title">
      <h2 id="suggested-title" ref={heading} tabIndex={-1}>
        {t("suggested.title")}
      </h2>
      {online ? null : <Notice kind="warning">{t("suggested.offline")}</Notice>}
      {data === undefined ? (
        query.isError ? (
          failure()
        ) : (
          <LoadingState
            label={t("suggested.loading")}
            retryLabel={t("page.retry")}
            onRetry={retry}
          />
        )
      ) : (
        <>
          <p>{t("suggested.level", { level: data.level })}</p>
          {data.items.length === 0 ? null : (
            <ul className="listening-cards">
              {data.items.map((item) => (
                <Lesson key={item.section_id} item={item} />
              ))}
            </ul>
          )}
          {writing()}
          {query.isError ? failure() : null}
        </>
      )}
      <p role="status">{arrived}</p>
    </section>
  );
}

function Meanwhile({ section }: { section: ListeningSection }) {
  const { t } = useTranslation("listening");
  const caption = t("suggested.meanwhile", { title: section.title });
  return (
    <>
      <p>{caption}</p>
      <SectionTools sectionId={section.sectionId} title={section.title} label={caption} />
    </>
  );
}

function Lesson({ item }: { item: SuggestedLesson }) {
  const { t, i18n } = useTranslation("listening");
  const badge = useBadgeTexts();
  const accent = ACCENTS.find((value) => value === item.accent);
  const topic = item.topic === null ? null : `practice.topic.${item.topic}`;
  return (
    <li className="listening-card">
      <h3 className="listening-card__title">{item.title}</h3>
      <p className="drill-row">
        <Badge tone="ai">{badge.source(item.source)}</Badge>
        {accent === undefined ? null : <Badge>{t(`drill.accent.${accent}`)}</Badge>}
        {topic !== null && i18n.exists(topic, { ns: "listening" }) ? (
          <Badge>{t(topic)}</Badge>
        ) : null}
      </p>
      {item.audio === "ready" ? (
        <PracticeStart sectionId={item.section_id} lockReasons={[]} />
      ) : (
        <p>{t("suggested.noAudio")}</p>
      )}
    </li>
  );
}
