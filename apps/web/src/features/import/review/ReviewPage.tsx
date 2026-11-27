import {
  ConfirmDialog,
  EmptyState,
  LoadingState,
  Notice,
  OfflineBanner,
  Tabs,
} from "@learn-ielts/ui";
import { useQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useBlocker, useParams } from "react-router";

import type { PreviewQuestion, SectionPreview } from "../../../api/content";
import { useApi } from "../../../api/context";
import { ApiError } from "../../../api/errors";
import { useSession } from "../../../api/session";
import { Page } from "../../../app/Page";
import { QueryError } from "../../../app/QueryError";
import { useOnlineStatus } from "../../../app/useOnlineStatus";
import { NotFoundPage } from "../../coming-soon/NotFoundPage";
import { PageViewer } from "./PageViewer";
import type { Region } from "./PageViewer";
import { AudioPanel } from "./AudioPanel";
import { CheckBar } from "./CheckBar";
import { FinishBar } from "./FinishBar";
import type { FinishBlock } from "./FinishBar";
import { FinishDialog } from "./FinishDialog";
import { FinishedPanel } from "./FinishedPanel";
import { QuestionList } from "./QuestionList";
import { checkItemsOf, stepFrom } from "./check-items";
import { blocksOf, firstPageOf, known } from "./review-model";
import { sectionKey } from "./section-key";
import { useFinish } from "./use-finish";
import { useMediaQuery } from "./use-media-query";
import { useSectionEdits } from "./use-section-edits";
import "./review.css";

export const ERROR_CODES = [
  "MARK_OUT_OF_RANGE",
  "MARK_ORDER",
  "NO_AUDIO",
  "OUT_OF_RANGE",
  "TOO_MANY_EDITS",
  "NO_HINT",
  "VALIDATION_FAILED",
  "ANSWER_GROUPED",
  "QUESTION_NOT_FOUND",
] as const;
export const WIDE_QUERY = "(min-width: 960px)";

type View = "page" | "split";
interface Pick {
  number: number;
  tick: number;
}

function regionOf(question: PreviewQuestion | undefined): Region | "none" | null {
  if (question === undefined) {
    return null;
  }
  const ref = question.page_ref;
  return ref === undefined ? "none" : { question: question.number, page: ref.page, bbox: ref.bbox };
}

export function ReviewPage() {
  const { t } = useTranslation("import-review");
  const { importId = "" } = useParams();
  const api = useApi();

  const section = useQuery({
    queryKey: sectionKey(importId, "listening"),
    queryFn: () => api.getImportSection(importId, "listening"),
    retry: false,
    refetchOnWindowFocus: false,
  });

  if (section.isPending) {
    return (
      <LoadingState
        page
        label={t("states.loading")}
        retryLabel={t("states.retry", { ns: "app" })}
      />
    );
  }
  if (section.isError) {
    if (section.error instanceof ApiError && section.error.status === 404) {
      return <NotFoundPage />;
    }
    if (section.error instanceof ApiError && section.error.code === "NOT_READY") {
      return (
        <Page title={t("title")}>
          <Notice kind="info">
            <p role="status">{t("states.notReady")}</p>
            <Link to={`/import/${importId}`}>{t("states.backToProgress")}</Link>
          </Notice>
        </Page>
      );
    }
    return (
      <QueryError
        page
        error={section.error}
        onRetry={() => {
          void section.refetch();
        }}
      />
    );
  }
  return <ReviewBody importId={importId} section={section.data} />;
}

function ReviewBody({ importId, section }: { importId: string; section: SectionPreview }) {
  const { t } = useTranslation("import-review");
  const online = useOnlineStatus();
  const wide = useMediaQuery(WIDE_QUERY, true);
  const session = useSession();
  const edits = useSectionEdits({
    importId,
    skill: "listening",
    userId: session.data?.id ?? "",
    section,
    online,
  });
  const view = edits.view;
  const finish = useFinish(importId);
  const [tab, setTab] = useState<View>("split");
  const [pick, setPick] = useState<Pick | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const [focusRequest, setFocusRequest] = useState<Pick | null>(null);
  const bodies = useRef(new Map<number, HTMLElement>());

  const items = useMemo(() => checkItemsOf(view), [view]);
  const blocks = useMemo(
    () =>
      blocksOf(
        view,
        items.filter((item) => item.missing).map((item) => item.number),
      ),
    [view, items],
  );
  const initialPage = useMemo(() => firstPageOf(section.questions), [section.questions]);

  const unsent = useRef(0);
  unsent.current = edits.unsent;
  const blocker = useBlocker(
    ({ currentLocation, nextLocation }) =>
      unsent.current > 0 && currentLocation.pathname !== nextLocation.pathname,
  );
  useEffect(() => {
    if (edits.unsent === 0) {
      return undefined;
    }
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener("beforeunload", warn);
    return () => {
      window.removeEventListener("beforeunload", warn);
    };
  }, [edits.unsent]);

  const select = useCallback((number: number) => {
    setPick((current) => ({ number, tick: (current?.tick ?? 0) + 1 }));
  }, []);

  useEffect(() => {
    if (focusRequest === null) {
      return;
    }
    const body = bodies.current.get(focusRequest.number);
    if (body === undefined) {
      return;
    }
    if (typeof body.scrollIntoView === "function") {
      const calm =
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      body.scrollIntoView({ block: "center", behavior: calm ? "auto" : "smooth" });
    }
    body.focus();
  }, [focusRequest]);

  const register = useCallback((number: number, element: HTMLElement | null) => {
    if (element === null) {
      bodies.current.delete(number);
    } else {
      bodies.current.set(number, element);
    }
  }, []);

  const step = (direction: 1 | -1) => {
    const target = stepFrom(items, pick?.number ?? null, direction);
    if (target === undefined) {
      return;
    }
    select(target.number);
    setFocusRequest((current) => ({ number: target.number, tick: (current?.tick ?? 0) + 1 }));
    setAnnouncement(
      t("check.announce", {
        k: items.indexOf(target) + 1,
        n: items.length,
        question: target.number,
      }),
    );
  };

  const errorText = (code: string) => t(`errors.${known(ERROR_CODES, code)}`);
  const position = items.findIndex((item) => item.number === pick?.number) + 1;
  const selectedQuestion =
    pick === null ? undefined : view.questions.find((question) => question.number === pick.number);

  const header = (
    <CheckBar
      items={items}
      position={position}
      announcement={announcement}
      onStep={step}
      edits={edits}
    />
  );
  const audio = (
    <AudioPanel
      importId={importId}
      view={view}
      pick={pick === null ? null : { question: selectedQuestion, tick: pick.tick }}
      enqueue={edits.enqueue}
      partErrors={edits.partErrors}
      errorText={errorText}
    />
  );
  const list =
    view.questions.length === 0 && items.length === 0 ? (
      <EmptyState message={t("states.empty")} />
    ) : (
      <QuestionList
        blocks={blocks}
        selected={pick?.number ?? null}
        onSelect={select}
        onShowOnPage={
          wide
            ? undefined
            : (number) => {
                select(number);
                setTab("page");
              }
        }
        header={
          <>
            {header}
            {audio}
          </>
        }
        registerBody={register}
        errorOf={(number) => edits.questionErrors.get(number)}
        errorText={errorText}
        actionsOf={(question) => ({
          editing: editing === question.number,
          startEdit: () => {
            setEditing(question.number);
          },
          stopEdit: () => {
            setEditing(null);
          },
          saveAnswer: (values) => {
            edits.enqueue({ op: "set_answer", question: question.number, accepted: values });
            setEditing(null);
          },
          useAi: (values) => {
            edits.enqueue({ op: "set_answer", question: question.number, accepted: values });
          },
          clearFlag: (flag) => {
            edits.enqueue({ op: "clear_flag", question: question.number, flag });
          },
        })}
      />
    );
  const viewer = (
    <PageViewer
      importId={importId}
      initialPage={initialPage}
      region={regionOf(selectedQuestion)}
      tick={pick?.tick ?? 0}
      visible={wide || tab === "page"}
    />
  );

  let block: FinishBlock | null = null;
  if (!online) {
    block = "offline";
  } else if (edits.unsent > 0 || edits.save === "saving") {
    block = "unsaved";
  } else if (view.questions.length === 0 && items.length === 0) {
    block = "empty";
  }

  if (finish.gone) {
    return <NotFoundPage />;
  }
  if (finish.phase === "done") {
    return (
      <FinishedPanel
        importId={importId}
        testIds={finish.testIds}
        kept={items.filter((item) => !item.missing).length}
      />
    );
  }

  return (
    <Page title={t("title")}>
      {online ? null : <OfflineBanner>{t("states.offline")}</OfflineBanner>}
      <p>
        <Link to={`/import/${importId}`}>{t("states.backToProgress")}</Link>
      </p>
      {wide ? (
        <div className="review-split">
          <div className="review-split__page">{viewer}</div>
          <div className="review-split__list">{list}</div>
        </div>
      ) : (
        <Tabs<View>
          label={t("tabs.label")}
          value={tab}
          onChange={setTab}
          tabs={[
            { value: "page", label: t("tabs.page"), panel: viewer },
            { value: "split", label: t("tabs.split"), panel: list },
          ]}
        />
      )}
      <FinishBar count={items.length} block={block} finish={finish} />
      <FinishDialog count={items.length} finish={finish} />
      <ConfirmDialog
        open={blocker.state === "blocked"}
        onOpenChange={(open) => {
          if (!open) {
            blocker.reset?.();
          }
        }}
        title={t("leave.title")}
        description={t("leave.body")}
        closeLabel={t("leave.close")}
        confirmLabel={t("leave.confirm")}
        cancelLabel={t("leave.cancel")}
        danger
        onConfirm={() => {
          blocker.proceed?.();
        }}
      />
    </Page>
  );
}
