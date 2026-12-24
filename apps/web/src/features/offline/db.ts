export type StoreName = "pack" | "cards" | "audio" | "queue" | "conflicts" | "aliases" | "meta";

const DB_NAME = "learn-ielts-offline";
const DB_VERSION = 1;
const STORES: StoreName[] = ["pack", "cards", "audio", "queue", "conflicts", "aliases", "meta"];

export interface Row {
  key: string;
  value: unknown;
}

export interface Tx {
  get: (store: StoreName, key: string) => Promise<unknown>;
  put: (store: StoreName, key: string, value: unknown) => Promise<void>;
  del: (store: StoreName, key: string) => Promise<void>;
  /** Entries whose key starts with `prefix`, in key order. */
  list: (store: StoreName, prefix: string) => Promise<Row[]>;
  delPrefix: (store: StoreName, prefix: string) => Promise<void>;
}

const GONE = Symbol("deleted");

/** What IndexedDB refused to take. It wins over what the database holds. */
let held = freshHeld();
let volatile = false;
let version = 0;
let lock: Promise<unknown> = Promise.resolve();
let cached: { factory: IDBFactory; db: Promise<IDBDatabase> } | null = null;
const listeners = new Set<() => void>();

function freshHeld(): Map<StoreName, Map<string, unknown>> {
  return new Map(STORES.map((name) => [name, new Map<string, unknown>()]));
}

const heldIn = (store: StoreName): Map<string, unknown> =>
  held.get(store) ?? new Map<string, unknown>();

function changed(): void {
  version += 1;
  for (const listener of listeners) {
    listener();
  }
}

export function subscribeOffline(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export const offlineVersion = (): number => version;

/** True once something could not be stored: it then lives in this tab only. */
export const offlineIsVolatile = (): boolean => volatile;

/** Tests call this between cases. */
export function resetOfflineDb(): void {
  const old = cached;
  cached = null;
  held = freshHeld();
  volatile = false;
  lock = Promise.resolve();
  if (old !== null) {
    void old.db.then(
      (db) => {
        db.close();
      },
      () => undefined,
    );
  }
  changed();
}

function factory(): IDBFactory | null {
  try {
    return typeof indexedDB === "undefined" ? null : indexedDB;
  } catch {
    return null;
  }
}

function open(): Promise<IDBDatabase> {
  const from = factory();
  if (from === null) {
    return Promise.reject(new Error("IndexedDB is not available"));
  }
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

const range = (prefix: string): IDBKeyRange => IDBKeyRange.bound(prefix, `${prefix}\uffff`);

const byKey = (a: Row, b: Row): number => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0);

/** The rows of the database with what is held in memory on top. */
function merged(store: StoreName, prefix: string, rows: Row[]): Row[] {
  const out = new Map(rows.map((row) => [row.key, row.value]));
  for (const [key, value] of heldIn(store)) {
    if (!key.startsWith(prefix)) {
      continue;
    }
    if (value === GONE) {
      out.delete(key);
    } else {
      out.set(key, value);
    }
  }
  return [...out].map(([key, value]) => ({ key, value })).sort(byKey);
}

async function rowsOf(os: IDBObjectStore, prefix: string): Promise<Row[]> {
  const keys = asPromise(os.getAllKeys(range(prefix)));
  const values = asPromise(os.getAll(range(prefix)));
  const [names, found] = await Promise.all([keys, values]);
  return (names as string[]).map((key, index) => ({ key, value: (found as unknown[])[index] }));
}

function liveTx(tx: IDBTransaction, written: [StoreName, string][]): Tx {
  const get = async (store: StoreName, key: string): Promise<unknown> => {
    const kept = heldIn(store).get(key);
    if (kept !== undefined) {
      return kept === GONE ? undefined : kept;
    }
    return (await asPromise(tx.objectStore(store).get(key))) as unknown;
  };
  const list = async (store: StoreName, prefix: string) =>
    merged(store, prefix, await rowsOf(tx.objectStore(store), prefix));
  const del = async (store: StoreName, key: string) => {
    written.push([store, key]);
    await asPromise(tx.objectStore(store).delete(key));
  };
  return {
    get,
    list,
    del,
    put: async (store, key, value) => {
      written.push([store, key]);
      await asPromise(tx.objectStore(store).put(value, key));
    },
    delPrefix: async (store, prefix) => {
      for (const row of await list(store, prefix)) {
        await del(store, row.key);
      }
    },
  };
}

async function viaIdb<T>(mode: IDBTransactionMode, work: (tx: Tx) => Promise<T>): Promise<T> {
  const db = await open();
  const tx = db.transaction(STORES, mode);
  const finished = new Promise<void>((resolve, reject) => {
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
  finished.catch(() => undefined);
  const written: [StoreName, string][] = [];
  let result: T;
  try {
    result = await work(liveTx(tx, written));
  } catch (error) {
    // Nothing of a half-done change may be committed.
    tx.abort();
    throw error;
  }
  await finished;
  for (const [store, key] of written) {
    heldIn(store).delete(key);
  }
  return result;
}

/** The same work against memory, applied only when it ran to the end. */
async function inMemory<T>(work: (tx: Tx) => Promise<T>): Promise<T> {
  const pending = new Map<string, { store: StoreName; key: string; value: unknown }>();
  const stored = async (store: StoreName, prefix: string): Promise<Row[]> => {
    try {
      const db = await open();
      return await rowsOf(db.transaction(store, "readonly").objectStore(store), prefix);
    } catch {
      return [];
    }
  };
  const list = async (store: StoreName, prefix: string): Promise<Row[]> => {
    const rows = new Map(
      merged(store, prefix, await stored(store, prefix)).map((row) => [row.key, row.value]),
    );
    for (const write of pending.values()) {
      if (write.store === store && write.key.startsWith(prefix)) {
        if (write.value === GONE) {
          rows.delete(write.key);
        } else {
          rows.set(write.key, write.value);
        }
      }
    }
    return [...rows].map(([key, value]) => ({ key, value })).sort(byKey);
  };
  const set = (store: StoreName, key: string, value: unknown) => {
    pending.set(`${store}|${key}`, { store, key, value });
    return Promise.resolve();
  };
  const result = await work({
    list,
    get: async (store, key) => (await list(store, key)).find((row) => row.key === key)?.value,
    put: set,
    del: (store, key) => set(store, key, GONE),
    delPrefix: async (store, prefix) => {
      for (const row of await list(store, prefix)) {
        await set(store, row.key, GONE);
      }
    },
  });
  for (const write of pending.values()) {
    heldIn(write.store).set(write.key, write.value);
  }
  if (pending.size > 0) {
    volatile = true;
  }
  return result;
}

async function run<T>(mode: IDBTransactionMode, work: (tx: Tx) => Promise<T>): Promise<T> {
  try {
    return await viaIdb(mode, work);
  } catch {
    const next = lock.then(() => inMemory(work));
    lock = next.catch(() => undefined);
    return next;
  }
}

export const read = <T>(work: (tx: Tx) => Promise<T>): Promise<T> => run("readonly", work);

/** Every change of one call is one transaction. Listeners hear of it once it is stored. */
export async function write<T>(work: (tx: Tx) => Promise<T>): Promise<T> {
  const result = await run("readwrite", work);
  changed();
  return result;
}

/**
 * A `write` for work that was under way when the learner may have signed out: `alive` is asked
 * inside the transaction, so nothing lands behind a purge. Null when nothing was done.
 */
export const writeWhile = <T>(
  alive: () => boolean,
  work: (tx: Tx) => Promise<T>,
): Promise<T | null> => write((tx) => (alive() ? work(tx) : Promise.resolve(null)));
