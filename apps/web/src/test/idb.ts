import "fake-indexeddb/auto";
import { IDBFactory } from "fake-indexeddb";
import { beforeEach } from "vitest";

import { resetRoomDb } from "../features/room/store/db";

/** A fresh, empty IndexedDB for the next test. */
export function resetIdb(): void {
  globalThis.indexedDB = new IDBFactory();
  resetRoomDb();
}

/** Lets what the last test left in flight finish on its own database before the next one starts. */
beforeEach(async () => {
  await new Promise((resolve) => setTimeout(resolve, 20));
  resetIdb();
});
