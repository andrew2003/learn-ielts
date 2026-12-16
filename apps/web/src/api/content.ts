import type { ContentComponents, createGatewayClient } from "@learn-ielts/api";

import { unwrap } from "./unwrap";

type Schemas = ContentComponents["schemas"];
type Raw = ReturnType<typeof createGatewayClient>;
type WriteHeaders = (key: string) => { "Idempotency-Key": string; "X-Requested-With": "ielts-web" };

export type Upload = Schemas["Upload"];
export type UploadState = Schemas["UploadState"];
export type UploadedFile = Schemas["UploadedFile"];
export type CreateUploadRequest = Schemas["CreateUploadRequest"];
export type CreateImportRequest = Schemas["CreateImportRequest"];
export type ImportState = Schemas["ImportState"];
export type ImportPage = Schemas["ImportPage"];
export type ImportSummary = Schemas["ImportSummary"];
export type DetectedTestList = Schemas["DetectedTestList"];
export type TestSummary = Schemas["TestSummary"];
export type TestSetSummary = Schemas["TestSetSummary"];
export type TestSet = Schemas["TestSet"];
export type TestSetPage = Schemas["TestSetPage"];
export type TestPage = Schemas["TestPage"];
export type TestDetail = Schemas["TestDetail"];
export type SectionGroup = Schemas["SectionGroupLabels"];
export type SectionPreview = Schemas["SectionPreview"];
export type PreviewQuestion = Schemas["PreviewQuestion"];
export type SectionOp = Schemas["Op"];
export type PlaybackPlan = Schemas["PlaybackPlan"];
export type Skill = "listening" | "reading" | "writing" | "speaking";

export interface AudioMapItem {
  file_id: string;
  filename: string;
  duration_ms?: number;
  test: number | null;
  part: number | null;
  origin: "confirmed" | "suggested" | "none";
}

export interface AudioMap {
  confirmed: boolean;
  items: AudioMapItem[];
}

export interface AudioMapEntry {
  file_id: string;
  test: number;
  part: number;
}

export interface PageLink {
  url: string;
  expires_at: string;
  printed_number: string | null;
  rotation: 0 | 90 | 180 | 270;
}

export interface MediaLinkItem {
  type: "page" | "audio";
  id: string;
}

export interface MediaLink {
  url: string;
  expires_at: string;
}

export interface TestQuery {
  skill?: Skill;
  q?: string;
  question_type?: string;
  topic?: string;
  source?: string;
  done?: boolean;
}

export interface ContentCalls {
  createUpload: (body: CreateUploadRequest, key: string) => Promise<Upload>;
  getUpload: (uploadId: string) => Promise<UploadState>;
  cancelUpload: (uploadId: string, key: string) => Promise<void>;
  completeUpload: (
    uploadId: string,
    etags: { n: number; etag: string }[],
    key: string,
  ) => Promise<UploadedFile>;
  createImport: (body: CreateImportRequest, key: string) => Promise<ImportState>;
  listImports: (cursor: string | null) => Promise<ImportPage>;
  getImport: (importId: string) => Promise<ImportState>;
  retryImport: (importId: string, step: string, key: string) => Promise<ImportState>;
  listDetectedTests: (importId: string) => Promise<DetectedTestList>;
  selectTests: (importId: string, tests: number[], key: string) => Promise<ImportState>;
  getAudioMap: (importId: string) => Promise<AudioMap>;
  setAudioMap: (
    importId: string,
    items: AudioMapEntry[],
    key: string,
  ) => Promise<{ items: AudioMapEntry[] }>;
  getImportSection: (importId: string, skill: Skill) => Promise<SectionPreview>;
  editImportSection: (
    importId: string,
    skill: Skill,
    revision: number,
    ops: SectionOp[],
    key: string,
  ) => Promise<SectionPreview>;
  undoImportSection: (importId: string, skill: Skill, key: string) => Promise<SectionPreview>;
  completeImport: (
    importId: string,
    body: { visibility: "private" | "contribute"; confirm_warnings: boolean },
    key: string,
  ) => Promise<{ test_ids: string[] }>;
  getImportPage: (importId: string, page: number) => Promise<PageLink>;
  createMediaLinks: (items: MediaLinkItem[], key: string) => Promise<MediaLink[]>;
  listTestSets: (cursor: string | null) => Promise<TestSetPage>;
  getTestSet: (setId: string) => Promise<TestSet>;
  listTests: (query: TestQuery, cursor: string | null) => Promise<TestPage>;
  getTest: (testId: string) => Promise<TestDetail>;
}

export function contentCalls(raw: Raw, write: WriteHeaders): ContentCalls {
  const paging = (cursor: string | null) => (cursor === null ? {} : { cursor });
  return {
    createUpload: (body, key) =>
      unwrap(raw.POST("/api/v1/uploads", { params: { header: write(key) }, body })),
    getUpload: (uploadId) =>
      unwrap(raw.GET("/api/v1/uploads/{upload_id}", { params: { path: { upload_id: uploadId } } })),
    cancelUpload: (uploadId, key) =>
      unwrap(
        raw.DELETE("/api/v1/uploads/{upload_id}", {
          params: { path: { upload_id: uploadId }, header: write(key) },
        }),
      ),
    completeUpload: (uploadId, etags, key) =>
      unwrap(
        raw.POST("/api/v1/uploads/{upload_id}/complete", {
          params: { path: { upload_id: uploadId }, header: write(key) },
          body: { etags },
        }),
      ),
    createImport: (body, key) =>
      unwrap(raw.POST("/api/v1/imports", { params: { header: write(key) }, body })),
    listImports: (cursor) =>
      unwrap(raw.GET("/api/v1/imports", { params: { query: paging(cursor) } })),
    getImport: (importId) =>
      unwrap(raw.GET("/api/v1/imports/{import_id}", { params: { path: { import_id: importId } } })),
    retryImport: (importId, step, key) =>
      unwrap(
        raw.POST("/api/v1/imports/{import_id}/retry", {
          params: { path: { import_id: importId }, header: write(key) },
          body: { step },
        }),
      ),
    listDetectedTests: (importId) =>
      unwrap(
        raw.GET("/api/v1/imports/{import_id}/detected-tests", {
          params: { path: { import_id: importId } },
        }),
      ),
    selectTests: (importId, tests, key) =>
      unwrap(
        raw.POST("/api/v1/imports/{import_id}/select-tests", {
          params: { path: { import_id: importId }, header: write(key) },
          body: { tests },
        }),
      ),
    getAudioMap: (importId) =>
      unwrap(
        raw.GET("/api/v1/imports/{import_id}/audio-map", {
          params: { path: { import_id: importId } },
        }),
      ),
    setAudioMap: (importId, items, key) =>
      unwrap(
        raw.PUT("/api/v1/imports/{import_id}/audio-map", {
          params: { path: { import_id: importId }, header: write(key) },
          body: { items },
        }),
      ),
    getImportSection: (importId, skill) =>
      unwrap(
        raw.GET("/api/v1/imports/{import_id}/sections/{skill}", {
          params: { path: { import_id: importId, skill } },
        }),
      ),
    editImportSection: (importId, skill, revision, ops, key) =>
      unwrap(
        raw.PATCH("/api/v1/imports/{import_id}/sections/{skill}", {
          params: {
            path: { import_id: importId, skill },
            header: { ...write(key), "If-Match": `W/"${String(revision)}"` },
          },
          body: { ops },
        }),
      ),
    undoImportSection: (importId, skill, key) =>
      unwrap(
        raw.POST("/api/v1/imports/{import_id}/sections/{skill}/undo", {
          params: { path: { import_id: importId, skill }, header: write(key) },
        }),
      ),
    completeImport: (importId, body, key) =>
      unwrap(
        raw.POST("/api/v1/imports/{import_id}/complete", {
          params: { path: { import_id: importId }, header: write(key) },
          body,
        }),
      ),
    getImportPage: (importId, page) =>
      unwrap(
        raw.GET("/api/v1/imports/{import_id}/pages/{n}", {
          params: { path: { import_id: importId, n: page } },
        }),
      ),
    createMediaLinks: async (items, key) => {
      const answer = await unwrap(
        raw.POST("/api/v1/media/links", { params: { header: write(key) }, body: { items } }),
      );
      return answer.items;
    },
    listTestSets: (cursor) =>
      unwrap(raw.GET("/api/v1/test-sets", { params: { query: paging(cursor) } })),
    getTestSet: (setId) =>
      unwrap(
        raw.GET("/api/v1/test-sets/{test_set_id}", { params: { path: { test_set_id: setId } } }),
      ),
    listTests: (query, cursor) =>
      unwrap(
        raw.GET("/api/v1/tests", {
          params: {
            query: {
              ...(query.skill === undefined ? {} : { skill: query.skill }),
              ...(query.q === undefined || query.q === "" ? {} : { q: query.q }),
              ...(query.question_type === undefined || query.question_type === ""
                ? {}
                : { question_type: query.question_type }),
              ...(query.topic === undefined || query.topic === "" ? {} : { topic: query.topic }),
              ...(query.source === undefined || query.source === ""
                ? {}
                : { source: query.source }),
              ...(query.done === undefined ? {} : { done: query.done }),
              ...paging(cursor),
            },
          },
        }),
      ),
    getTest: (testId) =>
      unwrap(raw.GET("/api/v1/tests/{test_id}", { params: { path: { test_id: testId } } })),
  };
}
