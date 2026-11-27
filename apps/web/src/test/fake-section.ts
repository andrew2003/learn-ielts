import type { PlaybackPlan, PreviewQuestion, SectionPreview } from "../api/content";
import { problemBody } from "./fake-content";
import type { Failure } from "./fake-content";

export interface SilenceMark {
  at: number;
  duration: number;
}

export interface AudioModel {
  sourceDuration: number;
  start: number;
  end: number;
  silences: SilenceMark[];
}

/** The plan the server would send for one part. */
export function buildPlan(model: AudioModel): PlaybackPlan {
  const silences = [...model.silences].sort((a, b) => a.at - b.at);
  const segments: PlaybackPlan["segments"] = [];
  let play = 0;
  let position = model.start;
  const push = (kind: "audio" | "silence", from: number, length: number) => {
    segments.push(
      kind === "audio"
        ? {
            kind,
            source_start_ms: from,
            source_end_ms: from + length,
            play_start_ms: play,
            duration_ms: length,
          }
        : { kind, play_start_ms: play, duration_ms: length },
    );
    play += length;
  };
  for (const silence of silences) {
    const at = Math.min(Math.max(silence.at, model.start), model.end);
    if (at > position) {
      push("audio", position, at - position);
      position = at;
    }
    push("silence", 0, silence.duration);
  }
  if (model.end > position) {
    push("audio", position, model.end - position);
  }
  return {
    source_duration_ms: model.sourceDuration,
    play_duration_ms: play,
    segments,
  };
}

interface Snapshot {
  section: SectionPreview;
  models: Map<number, AudioModel>;
}

interface SectionRecord {
  owner: string;
  section: SectionPreview;
  models: Map<number, AudioModel>;
  history: Snapshot[];
  seen: Set<string>;
  notReady: boolean;
}

export interface PageEntry {
  rotation: 0 | 90 | 180 | 270;
  printed: string | null;
}

export interface EditCall {
  importId: string;
  ifMatch: string | null;
  key: string | null;
  body: unknown;
  status: number;
}

function reply(status: number, body: unknown, headers: { [name: string]: string } = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
      ...headers,
    },
  });
}

function failure(spec: Failure): Response {
  return reply(spec.status, problemBody(spec));
}

function isRecord(value: unknown): value is { [key: string]: unknown } {
  return typeof value === "object" && value !== null;
}

function clone<T>(value: T): T {
  return structuredClone(value);
}

const MAX_SILENCES = 200;

/** Section store of the fake content service: revision, `If-Match`, `op_id` skip, undo. */
export class FakeSections {
  private readonly records = new Map<string, SectionRecord>();
  readonly pages = new Map<string, PageEntry>();
  readonly editCalls: EditCall[] = [];
  readonly mediaRequests: { id: string; type: string }[][] = [];
  /** How long a page link or a media link lives, in milliseconds. */
  pageLifetimeMs = 3_600_000;
  mediaLifetimeMs = 3_600_000;
  sectionScripts: Failure[] = [];
  editScripts: Failure[] = [];
  mediaScripts: Failure[] = [];
  pageScripts: Failure[] = [];
  pageCalls = 0;
  mediaCalls = 0;
  private linkVersion = 0;

  addSection(
    importId: string,
    owner: string,
    section: SectionPreview,
    models: Map<number, AudioModel> = new Map(),
  ): void {
    this.records.set(importId, {
      owner,
      section: clone(section),
      models: clone(models),
      history: [],
      seen: new Set(),
      notReady: false,
    });
  }

  sectionOf(importId: string): SectionPreview | undefined {
    return this.records.get(importId)?.section;
  }

  giveTo(importId: string, owner: string): void {
    const found = this.records.get(importId);
    if (found !== undefined) {
      found.owner = owner;
    }
  }

  setNotReady(importId: string, value: boolean): void {
    const found = this.records.get(importId);
    if (found !== undefined) {
      found.notReady = value;
    }
  }

  /** Replace the questions behind the client's back, as a second device would. */
  replaceQuestions(importId: string, questions: PreviewQuestion[]): void {
    const found = this.records.get(importId);
    if (found !== undefined) {
      found.section = { ...found.section, revision: found.section.revision + 1, questions };
    }
  }

  /** Change the section behind the client's back, as a second device would. */
  bumpRevision(importId: string): void {
    const found = this.records.get(importId);
    if (found !== undefined) {
      found.section = { ...found.section, revision: found.section.revision + 1 };
    }
  }

  private etag(section: SectionPreview): { ETag: string } {
    return { ETag: `W/"${String(section.revision)}"` };
  }

  handle(
    method: string,
    url: URL,
    body: unknown,
    owner: string,
    headers: Headers,
    ownsImport: (importId: string) => boolean,
  ): Response | null {
    const missing = () => failure({ status: 404, code: "NOT_FOUND" });
    const section = /^\/api\/v1\/imports\/([^/]+)\/sections\/([a-z]+)(\/undo)?$/.exec(url.pathname);
    if (section !== null) {
      const importId = section[1] ?? "";
      const found = this.records.get(importId);
      if (!ownsImport(importId) || found?.owner !== owner || section[2] !== "listening") {
        return missing();
      }
      if (method === "GET") {
        const scripted = this.sectionScripts.shift();
        if (scripted !== undefined) {
          return failure(scripted);
        }
        if (found.notReady) {
          return failure({ status: 409, code: "NOT_READY" });
        }
        return reply(200, found.section, this.etag(found.section));
      }
      if (method === "PATCH") {
        return this.edit(importId, found, body, headers);
      }
      if (method === "POST" && section[3] === "/undo") {
        const previous = found.history.pop();
        if (previous === undefined) {
          return failure({ status: 409, code: "NOTHING_TO_UNDO" });
        }
        found.section = { ...previous.section, revision: found.section.revision + 1 };
        found.models = clone(previous.models);
        return reply(200, found.section, this.etag(found.section));
      }
    }

    const page = /^\/api\/v1\/imports\/([^/]+)\/pages\/(\d+)$/.exec(url.pathname);
    if (page !== null && method === "GET") {
      const importId = page[1] ?? "";
      if (!ownsImport(importId)) {
        return missing();
      }
      this.pageCalls += 1;
      const scripted = this.pageScripts.shift();
      if (scripted !== undefined) {
        return failure(scripted);
      }
      const n = Number(page[2]);
      const entry = this.pages.get(`${importId}:${String(n)}`);
      if (entry === undefined && n > 12) {
        return missing();
      }
      this.linkVersion += 1;
      return reply(200, {
        url: `https://files.test/p/${importId}/${String(n)}?v=${String(this.linkVersion)}`,
        expires_at: new Date(Date.now() + this.pageLifetimeMs).toISOString(),
        printed_number: entry === undefined ? String(n + 7) : entry.printed,
        rotation: entry?.rotation ?? 0,
      });
    }

    if (method === "POST" && url.pathname === "/api/v1/media/links") {
      this.mediaCalls += 1;
      const scripted = this.mediaScripts.shift();
      if (scripted !== undefined) {
        return failure(scripted);
      }
      const items =
        isRecord(body) && Array.isArray(body["items"])
          ? (body["items"] as { id: string; type: string }[])
          : [];
      this.mediaRequests.push(items);
      this.linkVersion += 1;
      return reply(200, {
        items: items.map((item) => ({
          url: `https://files.test/a/${item.id}?v=${String(this.linkVersion)}`,
          expires_at: new Date(Date.now() + this.mediaLifetimeMs).toISOString(),
        })),
      });
    }
    return null;
  }

  private edit(importId: string, found: SectionRecord, body: unknown, headers: Headers): Response {
    const call: EditCall = {
      importId,
      ifMatch: headers.get("If-Match"),
      key: headers.get("Idempotency-Key"),
      body,
      status: 0,
    };
    this.editCalls.push(call);
    const done = (response: Response) => {
      call.status = response.status;
      return response;
    };
    const scripted = this.editScripts.shift();
    if (scripted !== undefined) {
      return done(failure(scripted));
    }
    if (call.ifMatch !== `W/"${String(found.section.revision)}"`) {
      return done(failure({ status: 412, code: "PRECONDITION_FAILED" }));
    }
    const ops =
      isRecord(body) && Array.isArray(body["ops"])
        ? (body["ops"] as { [key: string]: unknown }[])
        : [];
    const before: Snapshot = { section: clone(found.section), models: clone(found.models) };
    const next = clone(found.section);
    const models = clone(found.models);
    const errors: { field: string; code: string }[] = [];
    const fresh: string[] = [];
    ops.forEach((op, index) => {
      const id = String(op["op_id"]);
      if (found.seen.has(id)) {
        return;
      }
      fresh.push(id);
      const bad = (field: string, code: string) => {
        errors.push({ field: `ops[${String(index)}].${field}`, code });
      };
      switch (op["op"]) {
        case "set_answer": {
          const question = next.questions.find((entry) => entry.number === op["question"]);
          const accepted = op["accepted"];
          if (question === undefined) {
            bad("question", "QUESTION_NOT_FOUND");
            return;
          }
          if (question.answers.effective?.group != null) {
            bad("question", "ANSWER_GROUPED");
            return;
          }
          if (!Array.isArray(accepted) || accepted.length === 0) {
            bad("accepted", "OUT_OF_RANGE");
            return;
          }
          setUserAnswer(question, accepted as string[]);
          return;
        }
        case "clear_flag": {
          const question = next.questions.find((entry) => entry.number === op["question"]);
          if (question === undefined) {
            bad("question", "NOT_FOUND");
            return;
          }
          question.flags = (question.flags ?? []).filter((flag) => flag !== op["flag"]);
          next.warnings = next.warnings.filter(
            (warning) => !(warning.question === op["question"] && warning.code === op["flag"]),
          );
          return;
        }
        case "set_audio_cut":
        case "insert_silence":
        case "dismiss_hint": {
          const part = Number(op["part"]);
          const model = models.get(part);
          if (model === undefined) {
            bad("part", "NO_AUDIO");
            return;
          }
          if (op["op"] === "dismiss_hint") {
            next.warnings = next.warnings.filter(
              (warning) => !(warning.part === part && warning.code === op["code"]),
            );
            return;
          }
          if (op["op"] === "set_audio_cut") {
            const start = Number(op["start_ms"]);
            const end = Number(op["end_ms"]);
            if (start < 0 || end > model.sourceDuration) {
              bad(start < 0 ? "start_ms" : "end_ms", "MARK_OUT_OF_RANGE");
              return;
            }
            if (start >= end) {
              bad("end_ms", "MARK_ORDER");
              return;
            }
            model.start = start;
            model.end = end;
            return;
          }
          const at = Number(op["at_ms"]);
          const duration = Number(op["duration_ms"]);
          if (at > model.sourceDuration) {
            bad("at_ms", "MARK_OUT_OF_RANGE");
            return;
          }
          if (duration < 1 || duration > 600_000) {
            bad("duration_ms", "OUT_OF_RANGE");
            return;
          }
          if (model.silences.length >= MAX_SILENCES) {
            bad("duration_ms", "TOO_MANY_EDITS");
            return;
          }
          model.silences.push({ at, duration });
          return;
        }
        default:
          bad("op", "VALIDATION_FAILED");
      }
    });
    if (errors.length > 0) {
      return done(failure({ status: 422, code: "VALIDATION_FAILED", errors }));
    }
    if (fresh.length > 0) {
      for (const part of next.parts) {
        const model = models.get(part.part);
        if (model !== undefined) {
          part.playback = buildPlan(model);
        }
      }
      for (const id of fresh) {
        found.seen.add(id);
      }
      found.history.push(before);
      found.section = { ...next, revision: found.section.revision + 1 };
      found.models = models;
    }
    return done(reply(200, found.section, this.etag(found.section)));
  }
}

function setUserAnswer(question: PreviewQuestion, accepted: string[]): void {
  question.answers = {
    ...question.answers,
    user: { accepted },
    effective: {
      source: "user",
      accepted,
      group: question.answers.effective?.group ?? null,
    },
  };
}
