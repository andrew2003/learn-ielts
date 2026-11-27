import { createApiClient } from "../api/client";
import type { ApiClient } from "../api/client";
import { FileUploader } from "../features/import/upload/uploader";
import type { Network, UploadSnapshot, UploaderDeps } from "../features/import/upload/uploader";
import { ResumeStore } from "../features/import/upload/resume-store";
import { uuidv7 } from "../api/uuid";
import { FakeGateway } from "./fake-gateway";

export class FakeNetwork implements Network {
  online = true;
  private readonly waiting: (() => void)[] = [];

  isOnline = (): boolean => this.online;

  whenOnline = (signal: AbortSignal): Promise<void> =>
    new Promise((resolve, reject) => {
      if (this.online) {
        resolve();
        return;
      }
      signal.addEventListener("abort", () => {
        reject(new DOMException("Aborted", "AbortError"));
      });
      this.waiting.push(resolve);
    });

  goOffline(): void {
    this.online = false;
  }

  goOnline(): void {
    this.online = true;
    for (const resolve of this.waiting.splice(0)) {
      resolve();
    }
  }
}

export function fileOf(name: string, size: number, type = "application/octet-stream"): File {
  const bytes = new Uint8Array(size);
  for (let i = 0; i < size; i += 4099) {
    bytes[i] = (i / 4099) % 251;
  }
  return new File([bytes], name, { type, lastModified: 1 });
}

export interface Harness {
  gateway: FakeGateway;
  api: ApiClient;
  network: FakeNetwork;
  store: ResumeStore;
  waits: number[];
  deps: UploaderDeps;
  snapshots: UploadSnapshot[];
  uploader: (file: File) => FileUploader;
}

export function harness(gateway = new FakeGateway({ signedIn: true })): Harness {
  const api = createApiClient({
    fetch: gateway.fetch,
    baseUrl: "http://gateway.test",
    appVersion: "0.1.0-test",
    onSessionLost: () => undefined,
  });
  const network = new FakeNetwork();
  const store = new ResumeStore(localStorage);
  const waits: number[] = [];
  const snapshots: UploadSnapshot[] = [];
  const deps: UploaderDeps = {
    api,
    transport: gateway.content.bucket,
    store,
    network,
    sleep: (milliseconds, signal) => {
      waits.push(milliseconds);
      return signal.aborted
        ? Promise.reject(new DOMException("Aborted", "AbortError"))
        : Promise.resolve();
    },
    random: () => 0,
    newKey: uuidv7,
  };
  return {
    gateway,
    api,
    network,
    store,
    waits,
    deps,
    snapshots,
    uploader: (file) =>
      new FileUploader(file, deps, (snapshot) => {
        snapshots.push(snapshot);
      }),
  };
}

import { ResumeStore as PageResumeStore } from "../features/import/upload/resume-store";
import { setUploadServices } from "../features/import/upload/services";
import { renderApp } from "./render-app";
import type { RenderOptions } from "./render-app";

export interface PageSetup {
  gateway: FakeGateway;
  network: FakeNetwork;
  waits: number[];
}

/** Plugs the fake bucket, an instant clock and a controllable network into the import page. */
export function pageSetup(gateway = new FakeGateway({ signedIn: true })): PageSetup {
  const network = new FakeNetwork();
  const waits: number[] = [];
  setUploadServices({
    transport: () => gateway.content.bucket,
    store: () => new PageResumeStore(localStorage),
    network,
    sleep: (milliseconds, signal) => {
      waits.push(milliseconds);
      return signal.aborted
        ? Promise.reject(new DOMException("Aborted", "AbortError"))
        : Promise.resolve();
    },
    random: () => 0,
  });
  return { gateway, network, waits };
}

export function renderImport(options: RenderOptions & { path?: string } = {}) {
  const setup = pageSetup(options.gateway);
  return {
    ...renderApp({ path: "/import", language: "en", ...options, gateway: setup.gateway }),
    setup,
  };
}

export { setUploadServices };
