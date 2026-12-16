import { Button, EmptyState, LoadingState, OfflineBanner } from "@learn-ielts/ui";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useParams } from "react-router";

import { Page } from "../../../app/Page";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { NotFoundPage } from "../../coming-soon/NotFoundPage";
import { drillEnv } from "./drill-env";
import { DrillItemView } from "./DrillItemView";
import { buildSession, DRILL_KINDS } from "./extract";
import type { DrillItem, DrillKind } from "./extract";
import { useDrillItems } from "./use-drill-items";
import "./drills.css";

export function DrillRoute() {
  const { kind } = useParams();
  const known = DRILL_KINDS.find((value) => value === kind);
  return known === undefined ? <NotFoundPage /> : <DrillPage key={known} kind={known} />;
}

interface Progress {
  items: DrillItem[] | null;
  at: number;
  score: number;
  hints: number;
  /** The first sentence after a navigation leaves the focus on the page heading. */
  moved: boolean;
}

const START: Progress = { items: null, at: 0, score: 0, hints: 0, moved: false };

function DrillPage({ kind }: { kind: DrillKind }) {
  const { t } = useTranslation("listening");
  const online = useOnlineStatus();
  const drill = useDrillItems(kind);
  const [seed, setSeed] = useState(() => drillEnv.now());
  const [progress, setProgress] = useState<Progress>(START);
  const [rate, setRate] = useState(1);

  if (progress.items === null && drill.state === "ready") {
    setProgress((old) => ({ ...old, items: buildSession(drill.items, seed) }));
  }

  const content = () => {
    const items = progress.items;
    const locked = items?.some((item) => drill.locked.has(item.sectionId)) === true;
    if (drill.state === "exam" || locked) {
      return <EmptyState message={t("drill.exam")} action={<BackToLearn />} />;
    }
    if (items === null) {
      if (drill.state === "error") {
        return <QueryError error={drill.error} onRetry={drill.retry} />;
      }
      if (drill.state === "empty") {
        return (
          <>
            <EmptyState
              message={t(`drill.empty.${kind}`)}
              action={
                <Link to="/import" className="ui-button ui-button--primary">
                  {t("drill.import")}
                </Link>
              }
            />
            {kind === "accents" ? <Link to="/library">{t("drill.toLibrary")}</Link> : null}
          </>
        );
      }
      return (
        <LoadingState
          label={t("drill.loading")}
          retryLabel={t("page.retry")}
          onRetry={drill.retry}
        />
      );
    }
    const item = items[progress.at];
    if (item === undefined) {
      return (
        <div className="drill">
          <p role="status">{t("drill.score", { score: progress.score, total: items.length })}</p>
          <p>{t("drill.hintsUsed", { count: progress.hints })}</p>
          <div className="drill-row">
            <Button
              autoFocus
              onClick={() => {
                setSeed(drillEnv.now());
                setProgress({ ...START, moved: true });
              }}
            >
              {t("drill.again")}
            </Button>
            <BackToLearn />
          </div>
        </div>
      );
    }
    return (
      <>
        <p>{t("drill.progress", { at: progress.at + 1, total: items.length })}</p>
        <DrillItemView
          key={`${String(seed)}:${item.id}`}
          item={item}
          links={drill.linksOf(item.sectionId)}
          refetchLinks={() => drill.refetchLinks(item.sectionId)}
          rate={rate}
          onRate={setRate}
          focusAnswer={progress.moved}
          onNext={(right, hinted) => {
            setProgress((old) => ({
              ...old,
              at: old.at + 1,
              score: old.score + (right ? 1 : 0),
              hints: old.hints + (hinted ? 1 : 0),
              moved: true,
            }));
          }}
        />
      </>
    );
  };

  return (
    <Page title={t(`drills.kind.${kind}`)}>
      {online ? null : <OfflineBanner>{t("drill.offline")}</OfflineBanner>}
      {kind === "traps" ? <p>{t("drill.pattern")}</p> : null}
      {content()}
    </Page>
  );
}

function BackToLearn() {
  const { t } = useTranslation("listening");
  return (
    <Link to="/listening/learn" className="ui-button ui-button--secondary">
      {t("drill.back")}
    </Link>
  );
}
