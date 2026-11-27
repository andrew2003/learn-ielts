import {
  Badge,
  Button,
  ConfirmDialog,
  LoadingState,
  Notice,
  SelectField,
  Table,
} from "@learn-ielts/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../api/context";
import type { AudioMapEntry, AudioMapItem, DetectedTestList, ImportState } from "../../api/content";
import { errorText } from "../../api/error-text";
import { ApiError } from "../../api/errors";
import { uuidv7 } from "../../api/uuid";
import { QueryError } from "../../app/QueryError";
import { formatDuration } from "./format";

interface Choice {
  test: string;
  part: string;
}

const ORIGINS = ["confirmed", "suggested", "none"];

export function audioKey(id: string) {
  return ["audio-map", id] as const;
}

function testNumbers(state: ImportState, detected: DetectedTestList | undefined): number[] {
  if (state.selected_tests.length > 0) {
    return [...state.selected_tests];
  }
  if (detected !== undefined && detected.items.length > 0) {
    return detected.items.map((item) => item.n);
  }
  return [1, 2, 3, 4];
}

export function AudioMapEditor({ state }: { state: ImportState }) {
  const { t } = useTranslation("import");
  const api = useApi();
  const queryClient = useQueryClient();
  const [edits, setEdits] = useState<Record<string, Choice>>({});
  const [serverErrors, setServerErrors] = useState<Set<string>>(new Set());
  const [resetting, setResetting] = useState(false);
  const key = useRef<{ body: string; key: string } | null>(null);
  const map = useQuery({
    queryKey: audioKey(state.id),
    queryFn: () => api.getAudioMap(state.id),
  });
  const detectedCache = queryClient.getQueryData<DetectedTestList>(["detected", state.id]);
  const tests = testNumbers(state, detectedCache);

  const save = useMutation({
    mutationFn: (items: AudioMapEntry[]) => {
      const body = JSON.stringify(items);
      if (key.current?.body !== body) {
        key.current = { body, key: uuidv7() };
      }
      return api.setAudioMap(state.id, items, key.current.key);
    },
    onSuccess: async () => {
      key.current = null;
      setEdits({});
      setServerErrors(new Set());
      await queryClient.invalidateQueries({ queryKey: audioKey(state.id) });
    },
  });

  if (map.isPending) {
    return (
      <LoadingState
        label={t("states.loading", { ns: "app" })}
        retryLabel={t("states.retry", { ns: "app" })}
      />
    );
  }
  if (map.isError) {
    return (
      <QueryError
        error={map.error}
        onRetry={() => {
          void map.refetch();
        }}
      />
    );
  }
  if (map.data.items.length === 0 || state.state === "completed") {
    return null;
  }

  const choiceOf = (item: AudioMapItem): Choice =>
    edits[item.file_id] ?? {
      test: item.test === null ? "" : String(item.test),
      part: item.part === null ? "" : String(item.part),
    };
  const filled = map.data.items.filter((item) => {
    const choice = choiceOf(item);
    return choice.test !== "" && choice.part !== "";
  });
  const counts = new Map<string, number>();
  for (const item of filled) {
    const choice = choiceOf(item);
    const slot = `${choice.test}-${choice.part}`;
    counts.set(slot, (counts.get(slot) ?? 0) + 1);
  }
  const duplicated = (item: AudioMapItem): boolean => {
    const choice = choiceOf(item);
    return (
      (choice.test !== "" &&
        choice.part !== "" &&
        (counts.get(`${choice.test}-${choice.part}`) ?? 0) > 1) ||
      serverErrors.has(item.file_id)
    );
  };
  const hasDuplicate = map.data.items.some(duplicated);
  const dirty = Object.keys(edits).length > 0;

  const update = (item: AudioMapItem, change: Partial<Choice>) => {
    setServerErrors(new Set());
    setEdits((old) => ({ ...old, [item.file_id]: { ...choiceOf(item), ...change } }));
  };

  const confirm = () => {
    if (
      map.data.items.some(
        (item) =>
          (counts.get(`${choiceOf(item).test}-${choiceOf(item).part}`) ?? 0) > 1 &&
          choiceOf(item).test !== "" &&
          choiceOf(item).part !== "",
      )
    ) {
      return;
    }
    const items: AudioMapEntry[] = filled.map((item) => ({
      file_id: item.file_id,
      test: Number(choiceOf(item).test),
      part: Number(choiceOf(item).part),
    }));
    save.mutate(items, {
      onError: (error) => {
        if (error instanceof ApiError && error.code === "PART_DUPLICATED") {
          const marked = new Set<string>();
          for (const entry of error.errors) {
            const index = /^items\[(\d+)\]$/.exec(entry.field)?.[1];
            const file = index === undefined ? undefined : items[Number(index)]?.file_id;
            if (file !== undefined) {
              marked.add(file);
            }
          }
          setServerErrors(marked);
        }
      },
    });
  };

  return (
    <section aria-labelledby="import-audio">
      <h2 id="import-audio">{t("audio.title")}</h2>
      {map.data.confirmed ? null : <Notice kind="info">{t("audio.notConfirmed")}</Notice>}
      <Table
        caption={t("audio.caption")}
        regionLabel={t("audio.region")}
        columns={[
          { key: "file", header: t("audio.file") },
          { key: "length", header: t("audio.length") },
          { key: "origin", header: t("audio.origin") },
          { key: "test", header: t("audio.test") },
          { key: "part", header: t("audio.part") },
        ]}
        rows={map.data.items.map((item) => {
          const choice = choiceOf(item);
          const error = duplicated(item)
            ? errorText(t, new ApiError({ status: 422, code: "PART_DUPLICATED" }))
            : undefined;
          return {
            id: item.file_id,
            cells: {
              file: item.filename,
              length: item.duration_ms === undefined ? "" : formatDuration(item.duration_ms),
              origin: (
                <Badge tone={item.origin === "confirmed" ? "success" : "neutral"}>
                  {t(`audio.originName.${ORIGINS.includes(item.origin) ? item.origin : "other"}`)}
                </Badge>
              ),
              test: (
                <SelectField
                  label={t("audio.testFor", { name: item.filename })}
                  value={choice.test}
                  onChange={(event) => {
                    update(item, { test: event.target.value });
                  }}
                >
                  <option value="">{t("audio.notUsed")}</option>
                  {tests.map((n) => (
                    <option key={n} value={String(n)}>
                      {t("choice.testName", { n })}
                    </option>
                  ))}
                </SelectField>
              ),
              part: (
                <SelectField
                  label={t("audio.partFor", { name: item.filename })}
                  value={choice.part}
                  error={error}
                  onChange={(event) => {
                    update(item, { part: event.target.value });
                  }}
                >
                  <option value="">{t("audio.notUsed")}</option>
                  {[1, 2, 3, 4].map((n) => (
                    <option key={n} value={String(n)}>
                      {t("detail.part", { n })}
                    </option>
                  ))}
                </SelectField>
              ),
            },
          };
        })}
      />
      <div className="import-actions">
        <Button loading={save.isPending} onClick={confirm}>
          {t("audio.confirm")}
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            setResetting(true);
          }}
        >
          {t("audio.reset")}
        </Button>
        {dirty ? <span className="import-reason">{t("audio.unsaved")}</span> : null}
      </div>
      {hasDuplicate ? <p className="import-error">{t("audio.fixDuplicates")}</p> : null}
      {save.isError &&
      !(save.error instanceof ApiError && save.error.code === "PART_DUPLICATED") ? (
        <QueryError
          error={save.error}
          onRetry={() => {
            confirm();
          }}
        />
      ) : null}
      <ConfirmDialog
        open={resetting}
        onOpenChange={setResetting}
        title={t("audio.resetTitle")}
        description={t("audio.resetText")}
        closeLabel={t("consent.close")}
        confirmLabel={t("audio.resetConfirm")}
        cancelLabel={t("audio.resetCancel")}
        busy={save.isPending}
        onConfirm={() => {
          save.mutate([], {
            onSuccess: () => {
              setResetting(false);
            },
            onError: () => {
              setResetting(false);
            },
          });
        }}
      />
    </section>
  );
}
