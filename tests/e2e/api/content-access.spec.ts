import { createHash, randomUUID } from "node:crypto";

import { expect, test } from "@playwright/test";

import { asRecord, listField, textField } from "../src/json";
import { pooledUser } from "../src/users";
import type { SignedInUser } from "../src/users";

let userA: SignedInUser;
let userB: SignedInUser;

interface Prepared {
  uploadId: string;
  fileId: string;
  importId: string;
  openUploadId: string;
}

let prepared: Prepared;

/** A tiny PDF: one part, and the first bytes say what it is. */
const PDF_BYTES = Buffer.from("%PDF-1.4\n%learn-ielts end-to-end test file\n%%EOF\n");

async function createUpload(
  user: SignedInUser,
  name: string,
  bytes: Buffer,
): Promise<{ uploadId: string; url: string }> {
  const reply = await user.client.send("POST", "/api/v1/uploads", {
    jar: user.jar,
    body: {
      filename: name,
      size_bytes: bytes.length,
      sha256: createHash("sha256").update(bytes).update(randomUUID()).digest("hex"),
      purpose: "import",
    },
  });
  expect(reply.status, reply.text).toBe(201);
  const body = asRecord(reply.json, "the upload");
  const parts = body["parts"] as { n: number; url: string }[];
  const first = parts[0];
  if (first === undefined) {
    throw new Error(`The upload has no part link: ${reply.text}`);
  }
  return { uploadId: textField(body, "upload_id"), url: first.url };
}

async function sendPart(url: string, bytes: Buffer): Promise<string> {
  const response = await fetch(url, { method: "PUT", body: new Uint8Array(bytes) });
  expect(response.status).toBe(200);
  const etag = response.headers.get("etag");
  if (etag === null) {
    throw new Error("The file store sent no ETag");
  }
  return etag;
}

/**
 * The parts of an import that only calls on it change. The state, the status of each step and
 * the ETag are left out: the import driver moves them on its own while the test runs.
 */
async function importOf(user: SignedInUser, id: string): Promise<unknown> {
  const reply = await user.client.send("GET", `/api/v1/imports/${id}`, { jar: user.jar });
  expect(reply.status).toBe(200);
  const body = asRecord(reply.json, "the import");
  return {
    id: body["id"],
    kind: body["kind"],
    selected_tests: body["selected_tests"],
    sections: body["sections"],
    steps: listField(body, "steps").map((step) => step["name"]),
  };
}

async function uploadOf(user: SignedInUser, id: string): Promise<unknown> {
  const reply = await user.client.send("GET", `/api/v1/uploads/${id}`, { jar: user.jar });
  expect(reply.status).toBe(200);
  return reply.json;
}

test.beforeAll(async () => {
  userA = await pooledUser("first");
  userB = await pooledUser("second");

  const { uploadId, url } = await createUpload(userA, "a.pdf", PDF_BYTES);
  const etag = await sendPart(url, PDF_BYTES);
  const done = await userA.client.send("POST", `/api/v1/uploads/${uploadId}/complete`, {
    jar: userA.jar,
    body: { etags: [{ n: 1, etag }] },
  });
  expect(done.status, done.text).toBe(200);
  const fileId = textField(done.json, "file_id");

  const started = await userA.client.send("POST", "/api/v1/imports", {
    jar: userA.jar,
    body: { kind: "test", file_ids: [fileId] },
  });
  expect(started.status, started.text).toBe(202);
  const open = await createUpload(userA, "open.pdf", PDF_BYTES);
  prepared = {
    uploadId,
    fileId,
    importId: textField(started.json, "id"),
    openUploadId: open.uploadId,
  };
});

interface Call {
  method: string;
  path: (ids: Prepared) => string;
  body?: unknown;
  headers?: Record<string, string>;
}

const CALLS: readonly Call[] = [
  { method: "GET", path: (ids) => `/api/v1/uploads/${ids.openUploadId}` },
  {
    method: "POST",
    path: (ids) => `/api/v1/uploads/${ids.openUploadId}/complete`,
    body: { etags: [{ n: 1, etag: "x" }] },
  },
  { method: "DELETE", path: (ids) => `/api/v1/uploads/${ids.openUploadId}` },
  { method: "GET", path: (ids) => `/api/v1/imports/${ids.importId}` },
  { method: "DELETE", path: (ids) => `/api/v1/imports/${ids.importId}` },
  { method: "GET", path: (ids) => `/api/v1/imports/${ids.importId}/detected-tests` },
  {
    method: "POST",
    path: (ids) => `/api/v1/imports/${ids.importId}/select-tests`,
    body: { tests: [1] },
  },
  { method: "GET", path: (ids) => `/api/v1/imports/${ids.importId}/audio-map` },
  {
    method: "PUT",
    path: (ids) => `/api/v1/imports/${ids.importId}/audio-map`,
    body: { items: [] },
  },
  {
    method: "POST",
    path: (ids) => `/api/v1/imports/${ids.importId}/retry`,
    body: { step: "checked" },
  },
  { method: "GET", path: (ids) => `/api/v1/imports/${ids.importId}/sections/listening` },
  {
    method: "PATCH",
    path: (ids) => `/api/v1/imports/${ids.importId}/sections/listening`,
    body: {
      ops: [
        {
          op: "set_answer",
          op_id: "0192f2a0-0000-7000-8000-000000000001",
          question: 1,
          accepted: ["stolen"],
        },
      ],
    },
    headers: { "If-Match": 'W/"1"' },
  },
  {
    method: "POST",
    path: (ids) => `/api/v1/imports/${ids.importId}/sections/listening/undo`,
    body: {},
  },
  {
    method: "POST",
    path: (ids) => `/api/v1/imports/${ids.importId}/complete`,
    body: { visibility: "private", confirm_warnings: true },
  },
  { method: "GET", path: () => `/api/v1/tests/${randomUUID()}` },
  { method: "GET", path: () => `/api/v1/test-sets/${randomUUID()}` },
];

test("f01_r19_matrix_rows_for_content_have_tests", async () => {
  const importBefore = await importOf(userA, prepared.importId);
  const uploadBefore = await uploadOf(userA, prepared.openUploadId);
  const completeBefore = await uploadOf(userA, prepared.uploadId);

  for (const call of CALLS) {
    const options = {
      jar: userB.jar,
      ...(call.body === undefined ? {} : { body: call.body }),
      ...(call.headers === undefined ? {} : { headers: call.headers }),
    };
    const theirs = await userB.client.send(call.method, call.path(prepared), options);
    const missing = await userB.client.send(
      call.method,
      call
        .path(prepared)
        .replace(prepared.importId, randomUUID())
        .replace(prepared.openUploadId, randomUUID()),
      options,
    );
    const label = `${call.method} ${call.path(prepared)}`;
    expect(theirs.status, label).toBe(404);
    expect(theirs.contentType, label).toContain("application/problem+json");
    expect(textField(theirs.json, "code"), label).toBe("NOT_FOUND");
    expect(textField(theirs.json, "trace_id"), label).not.toBe("");
    expect(missing.status, label).toBe(404);
    for (const field of ["status", "type", "title", "code"]) {
      expect(asRecord(theirs.json, "answer")[field], `${label} ${field}`).toEqual(
        asRecord(missing.json, "answer")[field],
      );
    }
  }

  const completeOfFile = await userB.client.send(
    "POST",
    `/api/v1/uploads/${prepared.uploadId}/complete`,
    { jar: userB.jar, body: { etags: [{ n: 1, etag: "x" }] } },
  );
  expect(completeOfFile.status).toBe(404);
  const links = await userB.client.send("POST", "/api/v1/media/links", {
    jar: userB.jar,
    body: { items: [{ type: "audio", id: prepared.fileId }] },
  });
  expect(links.status).toBe(404);
  const stolen = await userB.client.send("POST", "/api/v1/imports", {
    jar: userB.jar,
    body: { kind: "test", file_ids: [prepared.fileId] },
  });
  expect(stolen.status).toBe(404);

  expect(await importOf(userA, prepared.importId)).toEqual(importBefore);
  expect(await uploadOf(userA, prepared.openUploadId)).toEqual(uploadBefore);
  expect(await uploadOf(userA, prepared.uploadId)).toEqual(completeBefore);
  const listOfB = await userB.client.send("GET", "/api/v1/imports", { jar: userB.jar });
  expect(listOfB.status).toBe(200);
  expect(asRecord(listOfB.json, "the list")["items"]).toEqual([]);
  for (const path of ["/api/v1/tests", "/api/v1/test-sets"]) {
    const library = await userB.client.send("GET", path, { jar: userB.jar });
    expect(library.status, path).toBe(200);
    expect(asRecord(library.json, path)["items"], path).toEqual([]);
  }
});

test("f01_r19_content_answers_without_a_session_are_401", async () => {
  const paths = [
    ["GET", `/api/v1/imports/${prepared.importId}`],
    ["GET", `/api/v1/uploads/${prepared.openUploadId}`],
    ["POST", "/api/v1/media/links"],
  ] as const;
  for (const [method, path] of paths) {
    const reply = await userA.client.send(method, path, { body: {} });
    expect(reply.status, `${method} ${path}`).toBe(401);
  }
});
