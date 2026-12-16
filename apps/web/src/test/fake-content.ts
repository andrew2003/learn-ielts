import type { ContentComponents } from "@learn-ielts/api";

import type { AudioMap, AudioMapItem } from "../api/content";
import { FakeBucket } from "./fake-bucket";
import { FakeSections } from "./fake-section";

type Schemas = ContentComponents["schemas"];
type ImportState = Schemas["ImportState"];
type ImportSummary = Schemas["ImportSummary"];
type TestSummary = Schemas["TestSummary"];
type TestSetSummary = Schemas["TestSetSummary"];
type TestDetail = Schemas["TestDetail"];
type DetectedTests = Schemas["DetectedTestList"]["items"];

export interface Failure {
  status: number;
  code: string;
  retryAfter?: number;
  errors?: { field: string; code: string }[];
  extra?: Record<string, unknown>;
}

const MIB = 1024 * 1024;
const LIMITS: Record<string, number> = {
  pdf: 200 * MIB,
  docx: 50 * MIB,
  png: 20 * MIB,
  jpg: 20 * MIB,
  jpeg: 20 * MIB,
  webp: 20 * MIB,
  mp3: 150 * MIB,
  wav: 150 * MIB,
  m4a: 150 * MIB,
};
const KINDS: Record<string, "pdf" | "word" | "image" | "audio"> = {
  pdf: "pdf",
  docx: "word",
  png: "image",
  jpg: "image",
  jpeg: "image",
  webp: "image",
  mp3: "audio",
  wav: "audio",
  m4a: "audio",
};

interface UploadRecord {
  id: string;
  owner: string;
  sha: string;
  filename: string;
  size: number;
  partSize: number;
  linkVersion: number;
  cancelled: boolean;
  fileId: string | null;
}

interface ImportRecord {
  owner: string;
  state: ImportState;
  createdAt: string;
  fileIds: string[];
}

export function problemBody(failure: Failure): Record<string, unknown> {
  return {
    type: "about:blank",
    title: failure.code,
    status: failure.status,
    code: failure.code,
    trace_id: "0192f3c0-0000-7000-8000-00000000abcd",
    ...(failure.errors === undefined ? {} : { errors: failure.errors }),
    ...failure.extra,
  };
}

function reply(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  if (body === null || status === 204) {
    return new Response(null, { status, headers });
  }
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": status >= 400 ? "application/problem+json" : "application/json",
      ...headers,
    },
  });
}

function failure(spec: Failure): Response {
  return reply(
    spec.status,
    problemBody(spec),
    spec.retryAfter === undefined ? {} : { "Retry-After": String(spec.retryAfter) },
  );
}

let counter = 0;
function nextId(): string {
  counter += 1;
  return `0192f3c0-0000-7000-8000-${String(counter).padStart(12, "0")}`;
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot === -1 ? "" : name.slice(dot + 1).toLowerCase();
}

/** In-memory content service for the web tests; it answers like `content.yaml`. */
export class FakeContent {
  readonly bucket = new FakeBucket();
  readonly sections = new FakeSections();
  partSize = 8 * MIB;
  /** Pages reported for a finished PDF, by file name. */
  pages = new Map<string, number>();
  /** Outcomes of the next `completeUpload` calls of a file, by file name. */
  joinScripts = new Map<string, Failure[]>();
  /** Outcomes of the next `getUpload` calls. */
  getUploadScripts: Failure[] = [];
  createUploadScripts: Failure[] = [];
  cancelScripts: Failure[] = [];
  startScripts: Failure[] = [];
  selectScripts: Failure[] = [];
  audioScripts: Failure[] = [];
  detectedScripts: Failure[] = [];
  retryScripts: Failure[] = [];
  completeScripts: Failure[] = [];
  /** What a successful `completeImport` makes: the test ids and the import state afterwards. */
  completeResult: { testIds: string[]; importState: ImportState["state"] } = {
    testIds: ["0192f3c0-0000-7000-8000-0000000000e1"],
    importState: "completed",
  };
  readonly uploads = new Map<string, UploadRecord>();
  readonly imports = new Map<string, ImportRecord>();
  readonly detected = new Map<string, DetectedTests>();
  readonly audioMaps = new Map<string, AudioMap>();
  readonly tests: {
    owner: string;
    summary: TestSummary;
    detail?: TestDetail;
    gone?: boolean;
    /** The learner finished a section of this test. */
    done?: boolean;
  }[] = [];
  readonly testSets: { owner: string; summary: TestSetSummary; testIds: string[] }[] = [];
  readonly calls: string[] = [];
  readonly audioBodies: unknown[] = [];
  readonly selectBodies: unknown[] = [];
  readonly retryBodies: unknown[] = [];
  readonly createImportBodies: unknown[] = [];
  readonly listTestQueries: string[] = [];
  private readonly files = new Map<string, { owner: string; kind: string; pages?: number }>();

  addImport(owner: string, state: Partial<ImportState> = {}, createdAt = "2026-11-26T01:30:00Z") {
    const id = state.id ?? nextId();
    const full: ImportState = {
      id,
      kind: "test",
      state: "uploaded",
      selected_tests: [],
      steps: [],
      sections: {},
      ...state,
    };
    this.imports.set(id, { owner, state: full, createdAt, fileIds: [] });
    return full;
  }

  /** Hand an import and its section to another user, as when a second person signs in on the device. */
  giveTo(id: string, owner: string): void {
    const record = this.imports.get(id);
    if (record !== undefined) {
      record.owner = owner;
    }
    this.sections.giveTo(id, owner);
  }

  setImportState(id: string, patch: Partial<ImportState>): void {
    const record = this.imports.get(id);
    if (record !== undefined) {
      record.state = { ...record.state, ...patch };
    }
  }

  addTest(owner: string, summary: Partial<TestSummary> = {}, detail: Partial<TestDetail> = {}) {
    const id = summary.id ?? nextId();
    const full: TestSummary = {
      id,
      title: `Test ${String(this.tests.length + 1)}`,
      source: "user_upload",
      trust: "unverified",
      skills: ["listening"],
      labels: ["private"],
      ...summary,
    };
    const record: (typeof this.tests)[number] = {
      owner,
      summary: full,
      detail: {
        id,
        title: full.title,
        source: full.source,
        trust: full.trust,
        labels: full.labels,
        visibility: "private",
        sections: [
          { id: nextId(), skill: "listening", complete: true, exam_allowed: true, reasons: [] },
        ],
        ...detail,
      },
    };
    this.tests.push(record);
    return record;
  }

  addTestSet(owner: string, summary: Partial<TestSetSummary>, testIds: string[]) {
    const id = summary.id ?? nextId();
    this.testSets.push({
      owner,
      testIds,
      summary: {
        id,
        title: "Cambridge 19",
        test_count: testIds.length,
        source: "user_upload",
        created_at: "2026-11-26T01:30:00Z",
        ...summary,
      },
    });
    return id;
  }

  private nextFailure(list: Failure[]): Response | null {
    const spec = list.shift();
    return spec === undefined ? null : failure(spec);
  }

  private page(items: unknown[], url: URL): Response {
    const start = Number(url.searchParams.get("cursor") ?? "0");
    const size = Number(url.searchParams.get("limit") ?? "20");
    const slice = items.slice(start, start + size);
    const end = start + slice.length;
    const more = end < items.length;
    return reply(200, { items: slice, next_cursor: more ? String(end) : null, has_more: more });
  }

  /** `null` when the path is not a content path. */
  handle(
    method: string,
    url: URL,
    body: unknown,
    owner: string,
    headers: Headers = new Headers(),
  ): Response | null {
    const path = url.pathname;
    const record = `${method} ${path}`;
    const unknown = (): Response => failure({ status: 404, code: "NOT_FOUND" });
    const json = (value: unknown): Record<string, unknown> =>
      typeof value === "object" && value !== null ? (value as Record<string, unknown>) : {};
    const mine = (id: string) => {
      const found = this.imports.get(id);
      return found?.owner === owner ? found : undefined;
    };

    if (record === "POST /api/v1/uploads") {
      this.calls.push("createUpload");
      const scripted = this.nextFailure(this.createUploadScripts);
      if (scripted !== null) {
        return scripted;
      }
      const request = json(body);
      const filename = text(request["filename"]);
      const sha = text(request["sha256"]);
      const size = Number(request["size_bytes"] ?? 0);
      const extension = extensionOf(filename);
      if (!/^[0-9a-f]{64}$/.test(sha) || size < 1 || filename === "") {
        return failure({ status: 422, code: "VALIDATION_FAILED" });
      }
      const limit = LIMITS[extension];
      if (limit === undefined) {
        return failure({ status: 415, code: "UNSUPPORTED_FILE_TYPE" });
      }
      if (size > limit) {
        return failure({ status: 413, code: "FILE_TOO_LARGE" });
      }
      let upload = [...this.uploads.values()].find(
        (entry) => entry.owner === owner && entry.sha === sha && !entry.cancelled,
      );
      if (upload === undefined) {
        upload = {
          id: nextId(),
          owner,
          sha,
          filename,
          size,
          partSize: this.partSize,
          linkVersion: 0,
          cancelled: false,
          fileId: null,
        };
        this.uploads.set(upload.id, upload);
      }
      upload.linkVersion += 1;
      const count = Math.ceil(upload.size / upload.partSize);
      return reply(201, {
        upload_id: upload.id,
        part_size_bytes: upload.partSize,
        parts: Array.from({ length: count }, (_, index) => ({
          n: index + 1,
          url: `https://files.test/u/${upload.id}/${String(index + 1)}?v=${String(upload.linkVersion)}`,
        })),
        expires_at: "2026-11-28T01:30:00Z",
      });
    }

    const uploadMatch = /^\/api\/v1\/uploads\/([^/]+)(\/complete)?$/.exec(path);
    if (uploadMatch !== null) {
      const found = this.uploads.get(uploadMatch[1] ?? "");
      const upload = found?.owner === owner && !found.cancelled ? found : undefined;
      if (method === "GET") {
        this.calls.push("getUpload");
        const scripted = this.nextFailure(this.getUploadScripts);
        if (scripted !== null) {
          return scripted;
        }
        if (upload === undefined) {
          return unknown();
        }
        return reply(200, {
          upload_id: upload.id,
          state: upload.fileId === null ? "open" : "complete",
          part_size_bytes: upload.partSize,
          parts_done: [...this.bucket.partsOf(upload.id).keys()].sort((a, b) => a - b),
          expires_at: "2026-11-28T01:30:00Z",
        });
      }
      if (method === "DELETE") {
        this.calls.push("cancelUpload");
        const scripted = this.nextFailure(this.cancelScripts);
        if (scripted !== null) {
          return scripted;
        }
        if (upload === undefined) {
          return unknown();
        }
        upload.cancelled = true;
        return reply(204, null);
      }
      if (method === "POST" && uploadMatch[2] === "/complete") {
        this.calls.push("completeUpload");
        if (upload === undefined) {
          return unknown();
        }
        const scripted = this.nextFailure(this.joinScripts.get(upload.filename) ?? []);
        if (scripted !== null) {
          return scripted;
        }
        const sent = json(body)["etags"];
        const etags = Array.isArray(sent) ? (sent as { n: number; etag: string }[]) : [];
        const stored = this.bucket.partsOf(upload.id);
        const count = Math.ceil(upload.size / upload.partSize);
        const wrong: { field: string; code: string }[] = [];
        for (let n = 1; n <= count; n += 1) {
          const index = etags.findIndex((entry) => entry.n === n);
          if (index === -1 || stored.get(n) !== etags[index]?.etag) {
            wrong.push({ field: `etags[${String(n - 1)}]`, code: "MISSING" });
          }
        }
        if (wrong.length > 0) {
          return failure({ status: 409, code: "PARTS_MISSING", errors: wrong });
        }
        if (upload.fileId === null) {
          upload.fileId = nextId();
          const extension = extensionOf(upload.filename);
          const kind = KINDS[extension] ?? "pdf";
          const pages = kind === "pdf" ? (this.pages.get(upload.filename) ?? 12) : undefined;
          this.files.set(upload.fileId, {
            owner,
            kind,
            ...(pages === undefined ? {} : { pages }),
          });
        }
        const file = this.files.get(upload.fileId);
        return reply(200, {
          file_id: upload.fileId,
          kind: file?.kind ?? "pdf",
          ...(file?.pages === undefined ? {} : { pages: file.pages }),
        });
      }
    }

    if (record === "POST /api/v1/imports") {
      this.calls.push("createImport");
      this.createImportBodies.push(body);
      const scripted = this.nextFailure(this.startScripts);
      if (scripted !== null) {
        return scripted;
      }
      const request = json(body);
      const ids = Array.isArray(request["file_ids"]) ? (request["file_ids"] as string[]) : [];
      if (request["kind"] === "speaking_set") {
        return failure({
          status: 422,
          code: "VALIDATION_FAILED",
          errors: [{ field: "kind", code: "NOT_AVAILABLE" }],
        });
      }
      if (ids.some((id) => this.files.get(id)?.owner !== owner)) {
        return unknown();
      }
      const state = this.addImport(owner, {
        kind: request["kind"] as ImportState["kind"],
        state: "uploaded",
      });
      const created = this.imports.get(state.id);
      if (created !== undefined) {
        created.fileIds = ids;
      }
      return reply(202, state);
    }
    if (record === "GET /api/v1/imports") {
      const items: ImportSummary[] = [...this.imports.values()]
        .filter((entry) => entry.owner === owner)
        .reverse()
        .map((entry) => ({
          id: entry.state.id,
          kind: entry.state.kind,
          state: entry.state.state,
          created_at: entry.createdAt,
          updated_at: entry.createdAt,
        }));
      return this.page(items, url);
    }

    const importMatch = /^\/api\/v1\/imports\/([^/]+)(?:\/([a-z-]+))?$/.exec(path);
    if (importMatch !== null) {
      const found = mine(importMatch[1] ?? "");
      const sub = importMatch[2];
      if (sub === undefined && method === "GET") {
        this.calls.push("getImport");
        return found === undefined ? unknown() : reply(200, found.state);
      }
      if (found === undefined) {
        return unknown();
      }
      if (sub === "detected-tests" && method === "GET") {
        this.calls.push("listDetectedTests");
        const scripted = this.nextFailure(this.detectedScripts);
        if (scripted !== null) {
          return scripted;
        }
        return reply(200, { items: this.detected.get(found.state.id) ?? [] });
      }
      if (sub === "select-tests" && method === "POST") {
        this.calls.push("selectTests");
        this.selectBodies.push(body);
        const scripted = this.nextFailure(this.selectScripts);
        if (scripted !== null) {
          return scripted;
        }
        const tests = json(body)["tests"];
        found.state = {
          ...found.state,
          state: "tests_selected",
          selected_tests: Array.isArray(tests) ? (tests as number[]) : [],
        };
        return reply(202, found.state);
      }
      if (sub === "retry" && method === "POST") {
        this.calls.push("retryImport");
        this.retryBodies.push(body);
        const scripted = this.nextFailure(this.retryScripts);
        if (scripted !== null) {
          return scripted;
        }
        const step = json(body)["step"];
        const target = found.state.steps.find((entry) => entry.name === step);
        if (target?.status !== "failed") {
          return failure({ status: 409, code: "STEP_NOT_FAILED" });
        }
        found.state = {
          ...found.state,
          steps: found.state.steps.map((entry) =>
            entry.name === step ? { name: entry.name, status: "running" } : entry,
          ),
        };
        return reply(202, found.state);
      }
      if (sub === "complete" && method === "POST") {
        this.calls.push("completeImport");
        const scripted = this.nextFailure(this.completeScripts);
        if (scripted !== null) {
          return scripted;
        }
        found.state = { ...found.state, state: this.completeResult.importState };
        return reply(200, { test_ids: this.completeResult.testIds });
      }
      if (sub === "audio-map" && method === "GET") {
        this.calls.push("getAudioMap");
        return reply(200, this.audioMaps.get(found.state.id) ?? { confirmed: false, items: [] });
      }
      if (sub === "audio-map" && method === "PUT") {
        this.calls.push("setAudioMap");
        this.audioBodies.push(body);
        const scripted = this.nextFailure(this.audioScripts);
        if (scripted !== null) {
          return scripted;
        }
        const sent = json(body)["items"];
        const items = Array.isArray(sent)
          ? (sent as { file_id: string; test: number; part: number }[])
          : [];
        const previous = this.audioMaps.get(found.state.id) ?? { confirmed: false, items: [] };
        const next: AudioMapItem[] = previous.items.map((item) => {
          const hit = items.find((entry) => entry.file_id === item.file_id);
          return hit === undefined
            ? { ...item, test: null, part: null, origin: "none" as const }
            : { ...item, test: hit.test, part: hit.part, origin: "confirmed" as const };
        });
        this.audioMaps.set(found.state.id, { confirmed: items.length > 0, items: next });
        return reply(200, { items });
      }
    }

    const sectionAnswer = this.sections.handle(
      method,
      url,
      body,
      owner,
      headers,
      (importId) => mine(importId) !== undefined,
    );
    if (sectionAnswer !== null) {
      return sectionAnswer;
    }

    if (record === "GET /api/v1/test-sets") {
      return this.page(
        this.testSets.filter((entry) => entry.owner === owner).map((entry) => entry.summary),
        url,
      );
    }
    const setMatch = /^\/api\/v1\/test-sets\/([^/]+)$/.exec(path);
    if (setMatch !== null && method === "GET") {
      const set = this.testSets.find(
        (entry) => entry.owner === owner && entry.summary.id === setMatch[1],
      );
      if (set === undefined) {
        return unknown();
      }
      const tests = set.testIds
        .map((id) => this.tests.find((entry) => entry.summary.id === id)?.summary)
        .filter((entry): entry is TestSummary => entry !== undefined);
      return reply(200, { ...set.summary, tests });
    }
    if (record === "GET /api/v1/tests") {
      this.listTestQueries.push(url.search);
      const skill = url.searchParams.get("skill");
      const q = (url.searchParams.get("q") ?? "").toLowerCase();
      const type = url.searchParams.get("question_type");
      const topic = url.searchParams.get("topic");
      const source = url.searchParams.get("source");
      const done = url.searchParams.get("done");
      const items = this.tests
        .filter((entry) => entry.owner === owner && entry.gone !== true)
        .filter(
          (entry) =>
            type === null ||
            (entry.detail?.sections ?? []).some((section) =>
              (section.groups ?? []).some((group) => group.question_type?.value === type),
            ),
        )
        .filter((entry) => topic === null || entry.summary.topic?.value === topic)
        .filter((entry) => source === null || entry.summary.source === source)
        .filter((entry) => done === null || (entry.done === true) === (done === "true"))
        .map((entry) => entry.summary)
        .filter((entry) => skill === null || entry.skills.includes(skill))
        .filter((entry) => q === "" || entry.title.toLowerCase().includes(q));
      return this.page(items, url);
    }
    const testMatch = /^\/api\/v1\/tests\/([^/]+)$/.exec(path);
    if (testMatch !== null && method === "GET") {
      this.calls.push("getTest");
      const test = this.tests.find(
        (entry) => entry.owner === owner && entry.summary.id === testMatch[1],
      );
      if (test === undefined) {
        return unknown();
      }
      if (test.gone === true) {
        return failure({ status: 410, code: "WITHDRAWN" });
      }
      return reply(200, test.detail);
    }
    return null;
  }
}
