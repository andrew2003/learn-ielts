export type StoreName = "ops" | "meta" | "audio";

const DB_NAME = "learn-ielts-room";
const DB_VERSION = 1;
const STORES: StoreName[] = ["ops", "meta", "audio"];

/** Thin wrapper over IndexedDB; when the browser has none (or it fails) it falls back to memory. */
export interface RoomDb {
  get: (store: StoreName, key: string) => Promise<unknown>;
  put: (store: StoreName, key: string, value: unknown) => Promise<void>;
  del: (store: StoreName, key: string) => Promise<void>;
  /** Entries whose key starts with `prefix`, in key order. */
  list: (store: StoreName, prefix: string) => Promise<Row[]>;
  /** Read, change and write one key inside one transaction. */
  update: <T>(store: StoreName, key: string, change: (old: T | undefined) => T) => Promise<T>;
  delPrefix: (store: StoreName, prefix: string) => Promise<void>;
  /** Several reads and writes of one store as one step: nobody else sees the middle. */
  atomic: <T>(store: StoreName, work: (tx: AtomicStore) => Promise<T>) => Promise<T>;
  readonly persistent: boolean;
}

export interface Row {
  key: string;
  value: unknown;
}

export interface AtomicStore {
  get: (key: string) => Promise<unknown>;
  put: (key: string, value: unknown) => Promise<void>;
  del: (key: string) => Promise<void>;
}

type Memory = Record<StoreName, Map<string, unknown>>;

let memory: Memory = freshMemory();
let degraded = false;
const listeners = new Set<() => void>();
let cached: { factory: IDBFactory; db: Promise<IDBDatabase> } | null = null;

function freshMemory(): Memory {
  return { ops: new Map(), meta: new Map(), audio: new Map() };
}

/** True once a write could not reach IndexedDB: the answers then live in this tab only. */
export function isDegraded(): boolean {
  return degraded;
}

export function onDegraded(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function markDegraded(): void {
  if (!degraded) {
    degraded = true;
    for (const listener of listeners) {
      listener();
    }
  }
}

/** Tests call this between cases. */
export function resetRoomDb(): void {
  const old = cached;
  cached = null;
  memory = freshMemory();
  degraded = false;
  if (old !== null) {
    void old.db.then(
      (db) => {
        db.close();
      },
      () => undefined,
    );
  }
}

function factory(): IDBFactory | null {
  try {
    return typeof indexedDB === "undefined" ? null : indexedDB;
  } catch {
    return null;
  }
}

function open(from: IDBFactory): Promise<IDBDatabase> {
  if (cached?.factory === from) {
    return cached.db;
  }
  const db = new Promise<IDBDatabase>((resolve, reject) => {
    const request = from.open(DB_NAME, DB_VERSION);
    request.onupgradeneeded = () => {
      for (const name of STORES) {
        if (!request.result.objectStoreNames.contains(name)) {
          request.result.createObjectStore(name);
        }
      }
    };
    request.onsuccess = () => {
      resolve(request.result);
    };
    request.onerror = () => {
      reject(request.error ?? new Error("IndexedDB open failed"));
    };
    request.onblocked = () => {
      reject(new Error("IndexedDB open blocked"));
    };
  });
  cached = { factory: from, db };
  db.catch(() => {
    if (cached?.db === db) {
      cached = null;
    }
  });
  return db;
}

function prefixRange(prefix: string): IDBKeyRange {
  return IDBKeyRange.bound(prefix, `${prefix}￿`);
}

function done(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => {
      resolve();
    };
    tx.onerror = () => {
      reject(tx.error ?? new Error("IndexedDB transaction failed"));
    };
    tx.onabort = () => {
      reject(tx.error ?? new Error("IndexedDB transaction aborted"));
    };
  });
}

function asPromise<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => {
      resolve(request.result);
    };
    request.onerror = () => {
      reject(request.error ?? new Error("IndexedDB request failed"));
    };
  });
}

async function viaIdb<T>(
  mode: IDBTransactionMode,
  stores: StoreName,
  work: (store: IDBObjectStore, tx: IDBTransaction) => Promise<T>,
): Promise<T> {
  const from = factory();
  if (from === null) {
    throw new Error("IndexedDB is not available");
  }
  const db = await open(from);
  const tx = db.transaction(stores, mode);
  const finished = done(tx);
  const result = await work(tx.objectStore(stores), tx);
  await finished;
  return result;
}

function sortedEntries(map: Map<string, unknown>, prefix: string): Row[] {
  return [...map.entries()]
    .filter(([key]) => key.startsWith(prefix))
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([key, value]) => ({ key, value }));
}

async function attempt<T>(
  mode: IDBTransactionMode,
  store: StoreName,
  work: (os: IDBObjectStore, tx: IDBTransaction) => Promise<T>,
  fallback: () => T | Promise<T>,
): Promise<T> {
  if (degraded) {
    return fallback();
  }
  try {
    return await viaIdb(mode, store, work);
  } catch {
    markDegraded();
    return fallback();
  }
}

let memoryLock: Promise<unknown> = Promise.resolve();

export const roomDb: RoomDb = {
  atomic: <T>(store: StoreName, work: (tx: AtomicStore) => Promise<T>) =>
    attempt<T>(
      "readwrite",
      store,
      (os) =>
        work({
          get: async (key) => (await asPromise(os.get(key))) as unknown,
          put: async (key, value) => {
            await asPromise(os.put(value, key));
          },
          del: async (key) => {
            await asPromise(os.delete(key));
          },
        }),
      () => {
        const run = memoryLock.then(() =>
          work({
            get: (key) => Promise.resolve(memory[store].get(key)),
            put: (key, value) => {
              memory[store].set(key, value);
              return Promise.resolve();
            },
            del: (key) => {
              memory[store].delete(key);
              return Promise.resolve();
            },
          }),
        );
        memoryLock = run.catch(() => undefined);
        return run;
      },
    ),
  get persistent() {
    return !degraded && factory() !== null;
  },
  get: (store, key) =>
    attempt<unknown>(
      "readonly",
      store,
      async (os) => (await asPromise(os.get(key))) as unknown,
      () => memory[store].get(key),
    ),
  put: (store, key, value) =>
    attempt(
      "readwrite",
      store,
      async (os) => {
        await asPromise(os.put(value, key));
      },
      () => {
        memory[store].set(key, value);
      },
    ),
  del: (store, key) =>
    attempt(
      "readwrite",
      store,
      async (os) => {
        await asPromise(os.delete(key));
      },
      () => {
        memory[store].delete(key);
      },
    ),
  list: (store, prefix) =>
    attempt<Row[]>(
      "readonly",
      store,
      async (os) => {
        const keys = (await asPromise(os.getAllKeys(prefixRange(prefix)))) as string[];
        const values = (await asPromise(os.getAll(prefixRange(prefix)))) as unknown[];
        return keys.map((key, index) => ({ key, value: values[index] }));
      },
      () => sortedEntries(memory[store], prefix),
    ),
  update: <T>(store: StoreName, key: string, change: (old: T | undefined) => T) =>
    attempt<T>(
      "readwrite",
      store,
      async (os) => {
        const old = (await asPromise(os.get(key))) as T | undefined;
        const next = change(old);
        await asPromise(os.put(next, key));
        return next;
      },
      () => {
        const next = change(memory[store].get(key) as T | undefined);
        memory[store].set(key, next);
        return next;
      },
    ),
  delPrefix: (store, prefix) =>
    attempt(
      "readwrite",
      store,
      async (os) => {
        await asPromise(os.delete(prefixRange(prefix)));
      },
      () => {
        for (const key of [...memory[store].keys()]) {
          if (key.startsWith(prefix)) {
            memory[store].delete(key);
          }
        }
      },
    ),
};
