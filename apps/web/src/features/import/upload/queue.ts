import type { ApiClient } from "../../../api/client";
import { checkFile, classOf, MAX_FILES_PER_IMPORT } from "./limits";
import type { FileClass, Refusal } from "./limits";
import { FILE_CONCURRENCY, FileUploader } from "./uploader";
import type { UploadSnapshot, UploaderDeps } from "./uploader";
import type { UploadServices } from "./services";

export type ItemRefusal = Refusal | { reason: "count" };

export interface QueueItem {
  id: string;
  name: string;
  size: number;
  fileClass: FileClass | null;
  refusal: ItemRefusal | null;
  snapshot: UploadSnapshot | null;
}

export interface AddResult {
  duplicates: number;
  overLimit: number;
}

const TERMINAL = ["done", "failed", "cancelled"];

/** Holds the files of the page, starts at most two at a time, and tells the page on every change. */
export class UploadQueue {
  private items: QueueItem[] = [];
  private readonly uploaders = new Map<string, FileUploader>();
  private readonly meta = new Map<string, { lastModified: number }>();
  private readonly listeners = new Set<() => void>();
  private readonly started = new Set<string>();
  private counter = 0;
  private readonly deps: UploaderDeps;

  constructor(api: ApiClient, services: UploadServices) {
    this.deps = {
      api,
      transport: services.transport(),
      store: services.store(),
      network: services.network,
      sleep: services.sleep,
      random: services.random,
      newKey: services.newKey,
    };
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getItems = (): readonly QueueItem[] => this.items;

  private emit(): void {
    this.items = [...this.items];
    for (const listener of this.listeners) {
      listener();
    }
  }

  private patch(id: string, change: Partial<QueueItem>): void {
    this.items = this.items.map((item) => (item.id === id ? { ...item, ...change } : item));
    for (const listener of this.listeners) {
      listener();
    }
  }

  add(files: readonly File[]): AddResult {
    let duplicates = 0;
    let overLimit = 0;
    let accepted = this.items.filter((item) => item.refusal === null).length;
    for (const file of files) {
      const same = this.items.some(
        (item) =>
          item.name === file.name &&
          item.size === file.size &&
          this.meta.get(item.id)?.lastModified === file.lastModified,
      );
      if (same) {
        duplicates += 1;
        continue;
      }
      this.counter += 1;
      const id = `file-${String(this.counter)}`;
      this.meta.set(id, { lastModified: file.lastModified });
      const found = checkFile(file.name, file.size);
      let refusal: ItemRefusal | null = found;
      if (refusal === null && accepted >= MAX_FILES_PER_IMPORT) {
        refusal = { reason: "count" };
        overLimit += 1;
      }
      if (refusal === null) {
        accepted += 1;
        this.uploaders.set(
          id,
          new FileUploader(file, this.deps, (snapshot) => {
            this.patch(id, { snapshot });
            this.pump();
          }),
        );
      }
      this.items = [
        ...this.items,
        {
          id,
          name: file.name,
          size: file.size,
          fileClass: classOf(file.name),
          refusal,
          snapshot: null,
        },
      ];
    }
    this.emit();
    this.pump();
    return { duplicates, overLimit };
  }

  private running(): number {
    return this.items.filter((item) => {
      const phase = item.snapshot?.phase;
      return phase !== undefined && phase !== "queued" && !TERMINAL.includes(phase);
    }).length;
  }

  private pump(): void {
    let room = FILE_CONCURRENCY - this.running();
    for (const item of this.items) {
      if (room <= 0) {
        return;
      }
      const uploader = this.uploaders.get(item.id);
      if (uploader !== undefined && !this.started.has(item.id)) {
        this.started.add(item.id);
        room -= 1;
        void uploader.run();
      }
    }
  }

  retry(id: string): void {
    void this.uploaders.get(id)?.run();
  }

  async cancel(id: string): Promise<void> {
    await this.uploaders.get(id)?.cancel();
  }

  remove(id: string): void {
    const uploader = this.uploaders.get(id);
    const phase = this.items.find((item) => item.id === id)?.snapshot?.phase;
    if (uploader !== undefined && phase !== undefined && !TERMINAL.includes(phase)) {
      void uploader.cancel();
    }
    this.uploaders.delete(id);
    this.started.delete(id);
    this.meta.delete(id);
    this.items = this.items.filter((item) => item.id !== id);
    this.emit();
    this.pump();
  }

  /** Leaving the page stops the requests; a stored upload carries on when the file is chosen again. */
  dispose(): void {
    for (const uploader of this.uploaders.values()) {
      uploader.suspend();
    }
    this.listeners.clear();
  }
}
