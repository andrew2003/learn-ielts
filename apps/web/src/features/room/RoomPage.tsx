import {
  Badge,
  Button,
  ConfirmDialog,
  EmptyState,
  ErrorState,
  LoadingState,
  Notice,
  OfflineBanner,
} from "@learn-ielts/ui";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate, useParams } from "react-router";

import { useSession } from "../../api/session";
import { QueryError } from "../../app/QueryError";
import { NotFoundPage } from "../coming-soon/NotFoundPage";
import { markedIds, rangeToOffsets, textSpans } from "./annotations/model";
import { Clock } from "./Clock";
import { PartView } from "./PartView";
import type { FocusRequest } from "./PartView";
import { QuestionBar } from "./QuestionBar";
import { ToolsStrip } from "./ToolsStrip";
import { ViewMenu } from "./ViewMenu";
import { useRoomView } from "./useRoomView";
import { blockOf } from "./questions/choice-model";
import { RoomLayout } from "./RoomLayout";
import { SoundCheck, StartControl, VolumeControl } from "./SoundCheck";
import { SubmitDialog } from "./SubmitDialog";
import { useRoom } from "./useRoom";
import type { RoomHandle } from "./useRoom";
import { useRoomAudio } from "./audio/useRoomAudio";
import { kindOf } from "./questions/registry";
import { PHONE_QUERY } from "./PartTabs";
import { useMediaQuery } from "../import/review/use-media-query";
import { useWakeLock } from "./wake-lock";
import { useSettings } from "../../app/settings";
import { PracticeBar, SPEEDS, SKIP_MS } from "./practice/PracticeBar";
import { PracticeClock } from "./practice/PracticeClock";
import { useToolsHidden } from "./practice/tools-store";
import { useListeningKeys } from "../listening/player/use-listening-keys";
import type { PracticeView } from "./practice/RevealMark";
import { LookupDialog } from "../vocab/LookupDialog";
import type { LookupRequest } from "../vocab/LookupDialog";
import { lookupAtPoint, lookupFromSelection } from "./lookup/word-at";
import "./room.css";

const MARK_KEYS = { 600: "clock10", 300: "clock5", 60: "clock1", 30: "clock30s" } as const;

export function RoomPage() {
  const { attemptId = "" } = useParams();
  const session = useSession();
  const userId = session.data?.id;
  if (userId === undefined) {
    return null;
  }
  return <RoomShell key={`${userId}:${attemptId}`} attemptId={attemptId} userId={userId} />;
}

function Holder({ room }: { room: RoomHandle }) {
  const { t, i18n } = useTranslation("room");
  const holder = room.holder;
  const time =
    holder === null
      ? null
      : new Intl.DateTimeFormat(i18n.language, { timeStyle: "short" }).format(
          new Date(holder.lastSeenAt),
        );
  return (
    <p>
      {holder === null || time === null
        ? t("claim.unknown")
        : t("claim.message", { device: holder.deviceName, time })}
    </p>
  );
}

function RoomShell({ attemptId, userId }: { attemptId: string; userId: string }) {
  const { t } = useTranslation("room");
  const room = useRoom(attemptId, userId);
  const content = room.content;
  const audio = useRoomAudio(room, content);
  const [manualPart, setManualPart] = useState<number | null>(null);
  const [followPart, setFollowPart] = useState<number | null>(null);
  const [currentNumber, setCurrentNumber] = useState<number | null>(null);
  const [focusRequest, setFocusRequest] = useState<FocusRequest | null>(null);
  const [persistRefused, setPersistRefused] = useState(false);
  const [sending, setSending] = useState(false);
  const [sendFailed, setSendFailed] = useState(false);
  const [submitAsk, setSubmitAsk] = useState(false);
  const navigate = useNavigate();
  const [noteOpen, setNoteOpen] = useState<number | null>(null);
  const noteButton = useRef<HTMLButtonElement>(null);
  const nonce = useRef(0);
  const view = useRoomView();
  const phone = useMediaQuery(PHONE_QUERY, false);
  const { phase } = room;
  const practiceMode = room.mode === "practice";
  const exam = phase === "exam" || phase === "review" || phase === "interrupted";
  const showBar = exam || phase === "practice" || phase === "lost";
  const tools = useToolsHidden();
  const viewButton = useRef<HTMLButtonElement>(null);
  const { shortcuts } = useSettings();
  const barShown = practiceMode && phase === "practice" && !tools.hidden;
  const { practice: practiceAudio } = audio;
  const [lookup, setLookup] = useState<LookupRequest | null>(null);
  // An exam, and practice that looks like one, has no way to a meaning.
  const lookupOn = barShown;
  if (!lookupOn && lookup !== null) {
    setLookup(null);
  }
  useListeningKeys(barShown && shortcuts && lookup === null, (key) => {
    switch (key) {
      case "toggle":
        void practiceAudio.toggle();
        break;
      case "back":
        void practiceAudio.seekBy(-SKIP_MS);
        break;
      case "forward":
        void practiceAudio.seekBy(SKIP_MS);
        break;
      case "setA":
        practiceAudio.markA();
        break;
      case "setB":
        practiceAudio.markB();
        break;
      case "slower":
      case "faster": {
        const at = SPEEDS.indexOf(practiceAudio.rate as (typeof SPEEDS)[number]);
        const next =
          SPEEDS[Math.min(Math.max(at + (key === "faster" ? 1 : -1), 0), SPEEDS.length - 1)];
        if (next !== undefined) {
          void practiceAudio.setRate(next);
        }
        break;
      }
    }
  });
  useWakeLock(audio.playing);

  useEffect(() => {
    const storage = (navigator as { storage?: { persist?: () => Promise<boolean> } }).storage;
    void storage?.persist?.().then(
      (granted) => {
        setPersistRefused(!granted);
      },
      () => undefined,
    );
  }, []);

  const questions = useMemo(
    () => [...(content?.questions ?? [])].sort((a, b) => a.number - b.number),
    [content],
  );
  const parts = useMemo(
    () =>
      [
        ...new Set([...(content?.parts ?? []).map((p) => p.part), ...questions.map((q) => q.part)]),
      ].sort((a, b) => a - b),
    [content, questions],
  );

  const { resultPath } = room;
  useEffect(() => {
    if (resultPath !== null) {
      void navigate(resultPath, { replace: true });
    }
  }, [resultPath, navigate]);

  const annotations = room.annotations;
  const marked = useMemo(() => markedIds(annotations.items), [annotations.items]);
  const current = useMemo(
    () => questions.find((q) => q.number === currentNumber) ?? null,
    [questions, currentNumber],
  );

  // The visible Part follows the audio until the learner picks one.
  useEffect(() => {
    if (manualPart !== null || !audio.playing) {
      return undefined;
    }
    const timer = setInterval(() => {
      setFollowPart(audio.playingPart());
    }, 1000);
    return () => {
      clearInterval(timer);
    };
  }, [audio, manualPart]);

  const part = manualPart ?? followPart ?? parts[0] ?? 1;

  // The tools work on the question last focused, else the first of the Part on screen.
  const target =
    current !== null && current.part === part
      ? current
      : (questions.find((q) => q.part === part) ?? null);
  const targetIds =
    target === null
      ? []
      : kindOf(target.question_type) === "choice_many"
        ? blockOf(
            target,
            questions.filter((q) => q.part === target.part),
          ).map((q) => q.id)
        : [target.id];
  const targetMarked = targetIds.length > 0 && targetIds.every((id) => marked.has(id));

  const highlightSelection = () => {
    if (target === null) {
      return;
    }
    const selection = window.getSelection();
    if (selection !== null && selection.rangeCount > 0 && !selection.isCollapsed) {
      const range = selection.getRangeAt(0);
      const node = range.commonAncestorContainer;
      const element = node instanceof Element ? node : node.parentElement;
      const root = element?.closest("[data-prompt]") ?? null;
      const id = root?.getAttribute("data-question") ?? null;
      if (root !== null && id !== null) {
        annotations.highlight(id, rangeToOffsets(root, range));
        selection.removeAllRanges();
      }
      return;
    }
    annotations.highlight(target.id, textSpans(target.prompt));
  };

  const lookupSource = {
    promptOf: (id: string) => questions.find((q) => q.id === id)?.prompt,
    sectionId: content?.section_id,
  };

  const closeNote = () => {
    setNoteOpen(null);
    noteButton.current?.focus();
  };

  const request = useCallback((number: number) => {
    nonce.current += 1;
    setFocusRequest({ number, nonce: nonce.current });
  }, []);

  const selectPart = (next: number) => {
    room.commitAll();
    setManualPart(next);
  };

  const select = (number: number) => {
    const target = questions.find((q) => q.number === number);
    if (target === undefined) {
      return;
    }
    if (target.part !== part) {
      room.commitAll();
    }
    setManualPart(target.part);
    request(number);
  };

  const nextPart = () => {
    const next = parts[parts.indexOf(part) + 1];
    if (next === undefined) {
      return;
    }
    room.commitAll();
    setManualPart(next);
    const first = questions.find((q) => q.part === next && kindOf(q.question_type) !== "other");
    if (first !== undefined) {
      request(first.number);
    }
  };

  const answered = useMemo(
    () =>
      new Set(
        Object.entries(room.values)
          .filter(([, value]) => value !== null && value.length > 0)
          .map(([id]) => id),
      ),
    [room.values],
  );

  const emptyNumbers = questions.filter((q) => !answered.has(q.id)).map((q) => q.number);
  const markedNumbers = questions.filter((q) => marked.has(q.id)).map((q) => q.number);

  const onMark = useCallback(
    (seconds: number) => {
      const key = MARK_KEYS[seconds as keyof typeof MARK_KEYS];
      room.announce(key);
    },
    [room.announce],
  );

  const liveText = (() => {
    const a = room.announcement;
    if (a === null) {
      return "";
    }
    switch (a.key) {
      case "answerUpdated":
        return t("answerUpdated");
      case "clock10":
        return t("clock.ann10");
      case "clock5":
        return t("clock.ann5");
      case "clock1":
        return t("clock.ann1");
      case "clock30s":
        return t("clock.ann30");
    }
  })();

  if (room.notFound) {
    return (
      <RoomLayout
        phase="not_found"
        banner={null}
        header={<p className="room__title">{t("title")}</p>}
        footer={null}
        live={null}
        dialogs={null}
      >
        <NotFoundPage />
      </RoomLayout>
    );
  }

  const offline = !room.online || room.sendFailing;
  const banner = offline ? (
    <OfflineBanner>
      {!room.online
        ? room.pendingCount > 0
          ? t("offline.waiting", { count: room.pendingCount })
          : t("offline.saved")
        : t("offline.retrying", { count: room.pendingCount })}
    </OfflineBanner>
  ) : null;

  const limit = content?.rules?.interrupt_limit?.count;
  const practiceView: PracticeView = {
    policy: room.practice?.reveal ?? "at_end",
    revealed: room.reveal.revealed,
    frozen: room.reveal.frozen,
    busy: room.reveal.busy,
    onCheck: (scope) => {
      void room.reveal.reveal(scope);
    },
  };

  const header = (
    <>
      <h1 className="room__title">{t("title")}</h1>
      {practiceMode ? (
        room.practice?.timer_ms === undefined ? null : (
          <PracticeClock base={room.clock} />
        )
      ) : (
        <Clock base={room.clock} running={phase === "exam" || phase === "review"} onMark={onMark} />
      )}
      {room.pendingCount > 0 ? (
        <Badge tone="warning">{t("pending", { count: room.pendingCount })}</Badge>
      ) : null}
      {room.flags.includes("INTERRUPTED") ? (
        <Badge tone="warning">{t("interruption.label")}</Badge>
      ) : null}
      {room.flags.includes("INTERRUPTED") && limit !== undefined && room.interruptions !== null ? (
        <span className="room-header__note">
          {t("interruption.used", { count: room.interruptions.count, max: limit })}
        </span>
      ) : null}
      <Button
        variant="secondary"
        onClick={() => {
          room.askExit(true);
        }}
      >
        {t("exit")}
      </Button>
      <ViewMenu view={view} buttonRef={viewButton} {...(practiceMode ? { tools } : {})} />
      {phase === "exam" || phase === "review" || phase === "practice" ? (
        <Button
          loading={room.submitState === "sending"}
          onClick={() => {
            room.commitAll();
            setSubmitAsk(true);
          }}
        >
          {t("submit.button")}
        </Button>
      ) : null}
    </>
  );

  const claimBlock = (
    <section className="room-panel" aria-labelledby="room-claim-title">
      <h2 id="room-claim-title">{t("claim.title")}</h2>
      <Holder room={room} />
      {room.claimError === null ? null : <QueryError error={room.claimError} />}
      <Button
        loading={room.claiming}
        onClick={() => {
          void room.claim();
        }}
      >
        {room.claiming ? t("claim.busy") : t("claim.button")}
      </Button>
    </section>
  );

  const lostBlock = (
    <section className="room-panel" aria-labelledby="room-lost-title">
      <h2 id="room-lost-title">{t("lost.title")}</h2>
      <p>{t("lost.message")}</p>
      {sendFailed ? (
        <Notice kind="error">
          <span role="alert">{t("lost.failed")}</span>
        </Notice>
      ) : null}
      <div className="room-panel__actions">
        <Button
          loading={room.claiming}
          onClick={() => {
            void room.claim();
          }}
        >
          {t("lost.continue")}
        </Button>
        <Button
          variant="secondary"
          loading={sending}
          onClick={() => {
            setSending(true);
            setSendFailed(false);
            void room.sendAndLeave().then((ok) => {
              setSending(false);
              setSendFailed(!ok);
            });
          }}
        >
          {t("lost.send")}
        </Button>
      </div>
    </section>
  );

  const closedBlock = (
    <section className="room-panel" aria-labelledby="room-closed-title">
      <h2 id="room-closed-title">{t("closed.title")}</h2>
      <p>{t("closed.message")}</p>
      <Link to="/library">{t("closed.back")}</Link>
    </section>
  );

  const reviewMinutes = Math.round((content?.rules?.review_ms ?? 120_000) / 60_000);
  const hiddenPractice = practiceMode && phase === "practice" && tools.hidden;
  const needsContinue =
    (phase === "exam" || hiddenPractice) && !audio.playing && !audio.ended && !audio.starting;

  const continuePanel = (
    <section className="room-panel" aria-labelledby="room-continue-title">
      <h2 id="room-continue-title">{t("soundCheck.continueTitle")}</h2>
      <p>{t("soundCheck.continueIntro")}</p>
      <StartControl
        audio={audio}
        online={room.online}
        needsSound={false}
        label={t("start.continue")}
        onPress={() => void (hiddenPractice ? practiceAudio.toggle() : audio.continueExam())}
      />
    </section>
  );

  let body: React.ReactNode;
  if (phase === "error" && room.loadError !== null && room.loadError !== undefined) {
    body = <QueryError error={room.loadError} onRetry={room.retryLoad} />;
  } else if (phase === "error") {
    body = <ErrorState kind="system" page title={t("otherState")} />;
  } else if (phase === "loading") {
    body = (
      <LoadingState
        page
        label={t("states.loading", { ns: "app" })}
        retryLabel={t("states.retry", { ns: "app" })}
      />
    );
  } else if (phase === "needs_claim") {
    body = claimBlock;
  } else if (phase === "closed") {
    body = closedBlock;
  } else if (content === null) {
    body =
      room.contentError === null || room.contentError === undefined ? (
        <LoadingState
          page
          label={t("states.loading", { ns: "app" })}
          retryLabel={t("states.retry", { ns: "app" })}
        />
      ) : (
        <QueryError error={room.contentError} onRetry={room.retryLoad} />
      );
  } else if (phase === "sound_check") {
    body = (
      <>
        {phone ? <Notice kind="info">{t("phone.reminder")}</Notice> : null}
        <SoundCheck audio={audio} online={room.online} onStart={() => void audio.start()} />
      </>
    );
  } else if (questions.length === 0) {
    body = <EmptyState message={t("empty")} />;
  } else {
    body = (
      <>
        <ToolsStrip
          readOnly={room.readOnly || target === null}
          marked={targetMarked}
          noteOpen={target !== null && noteOpen === target.number}
          full={annotations.full}
          noteRef={noteButton}
          onHighlight={highlightSelection}
          onClear={() => {
            if (target !== null) {
              annotations.clearHighlights(target.id);
            }
          }}
          onToggleMark={() => {
            annotations.setMark(targetIds, !targetMarked);
          }}
          onNote={() => {
            if (target !== null) {
              setNoteOpen(noteOpen === target.number ? null : target.number);
            }
          }}
          onLookup={
            lookupOn
              ? () => {
                  setLookup(lookupFromSelection(lookupSource));
                }
              : undefined
          }
        />
        {barShown ? (
          <PracticeBar
            audio={practiceAudio}
            playing={audio.playing}
            disabled={!audio.allReady || audio.unsupported}
            loading={audio}
            online={room.online}
            onHide={() => {
              tools.setHidden(true);
              viewButton.current?.focus();
            }}
          />
        ) : null}
        {needsContinue ? continuePanel : null}
        {phase === "lost" ? lostBlock : null}
        {phase === "review" ? (
          <Notice kind="info">
            <span role="status">
              {reviewMinutes === 1
                ? t("review.bannerOne")
                : t("review.banner", { minutes: reviewMinutes })}
            </span>
          </Notice>
        ) : null}
        {room.timeUp ? (
          <Notice kind="warning">
            <span role="status">{t("timeUpNotice")}</span>
          </Notice>
        ) : null}
        {room.flags.includes("INTERRUPT_LIMIT_EXCEEDED") ? (
          <Notice kind="warning">
            <span role="status">{t("interruption.limit")}</span>
          </Notice>
        ) : null}
        {phase === "interrupted" ? (
          <Notice kind="warning">
            <span role="status">{t("interrupted")}</span>
          </Notice>
        ) : null}
        {audio.stuck ? (
          <Button
            onClick={() => {
              void audio.resumeSound();
            }}
          >
            {t("audio.stuck")}
          </Button>
        ) : null}
        {phase === "exam" || phase === "practice" ? <VolumeControl audio={audio} /> : null}
        {/* The button above is the keyboard way; this only adds the click on a word. */}
        <div
          className="room-words"
          onClick={
            lookupOn
              ? (event) => {
                  const found = lookupAtPoint(
                    event.target as Element,
                    event.clientX,
                    event.clientY,
                    lookupSource,
                  );
                  if (found !== null) {
                    setLookup(found);
                  }
                }
              : undefined
          }
        >
          <PartView
            part={part}
            questions={questions}
            groups={content.question_groups}
            values={room.values}
            readOnly={room.readOnly}
            annotations={annotations.items}
            noteOpen={noteOpen}
            onNote={annotations.setNote}
            onCloseNote={closeNote}
            focusRequest={focusRequest}
            onAnswer={room.answer}
            onCommit={room.commit}
            onFocusNumber={setCurrentNumber}
            onNextPart={nextPart}
            practice={practiceMode ? practiceView : undefined}
          />
        </div>
      </>
    );
  }

  const notices = (
    <>
      {room.degraded ? (
        <Notice kind="warning">
          <span role="status">{t("degraded")}</span>
        </Notice>
      ) : null}
      {persistRefused ? (
        <Notice kind="info">
          <span role="status">{t("storage.notPersistent")}</span>
        </Notice>
      ) : null}
      {room.droppedNotice > 0 ? (
        <Notice kind="warning">
          <span role="status">{t("dropped", { count: room.droppedNotice })}</span>
        </Notice>
      ) : null}
      {room.submitState === "failed" ? (
        <Notice kind="error">
          <span role="alert">
            {t(room.submitProblem === "system" ? "submit.system" : "submit.retry")}
          </span>
        </Notice>
      ) : null}
      {room.reveal.problem === null ? null : (
        <Notice kind="error">
          <span role="alert">{t(`practice.reveal.problem.${room.reveal.problem}`)}</span>
        </Notice>
      )}
      {room.fixableCode === null ? null : (
        <Notice kind="error">
          <span role="alert">{t("sendProblem")}</span>
        </Notice>
      )}
    </>
  );

  return (
    <RoomLayout
      phase={phase}
      banner={banner}
      header={header}
      footer={
        showBar && content !== null ? (
          <QuestionBar
            parts={parts}
            currentPart={part}
            onPart={selectPart}
            questions={questions}
            answered={answered}
            marked={marked}
            currentNumber={currentNumber}
            onSelect={select}
          />
        ) : null
      }
      live={
        <div className="ui-visually-hidden" role="status" aria-live="polite">
          {liveText}
        </div>
      }
      dialogs={
        <>
          <SubmitDialog
            open={submitAsk}
            onOpenChange={setSubmitAsk}
            empty={emptyNumbers}
            marked={markedNumbers}
            audioRunning={phase === "exam"}
            onConfirm={() => {
              setSubmitAsk(false);
              void room.submit("user");
            }}
          />
          {lookupOn ? (
            <LookupDialog
              request={lookup}
              onClose={() => {
                setLookup(null);
              }}
            />
          ) : null}
          <ConfirmDialog
            open={room.exitAsked}
            onOpenChange={room.askExit}
            title={practiceMode ? t("practice.exitTitle") : t("exitDialog.title")}
            description={practiceMode ? t("practice.exitMessage") : t("exitDialog.message")}
            closeLabel={t("exitDialog.close")}
            confirmLabel={t("exitDialog.confirm")}
            cancelLabel={t("exitDialog.cancel")}
            onConfirm={() => {
              void room.exit();
            }}
          />
        </>
      }
    >
      {notices}
      {body}
    </RoomLayout>
  );
}
