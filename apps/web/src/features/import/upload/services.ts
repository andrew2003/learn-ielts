import { uuidv7 } from "../../../api/uuid";
import { ResumeStore } from "./resume-store";
import type { Transport } from "./transport";
import type { Network } from "./uploader";
import { createXhrTransport } from "./xhr-transport";

export interface UploadServices {
  transport: () => Transport;
  store: () => ResumeStore;
  network: Network;
  sleep: (milliseconds: number, signal: AbortSignal) => Promise<void>;
  random: () => number;
  newKey: () => string;
}

const browserNetwork: Network = {
  isOnline: () => navigator.onLine,
  whenOnline: (signal) =>
    new Promise((resolve, reject) => {
      if (navigator.onLine) {
        resolve();
        return;
      }
      const done = () => {
        window.removeEventListener("online", onOnline);
        signal.removeEventListener("abort", onAbort);
      };
      const onOnline = () => {
        done();
        resolve();
      };
      const onAbort = () => {
        done();
        reject(new DOMException("Aborted", "AbortError"));
      };
      window.addEventListener("online", onOnline);
      signal.addEventListener("abort", onAbort);
    }),
};

const browserServices: UploadServices = {
  transport: () => createXhrTransport(),
  store: () => new ResumeStore(localStorage),
  network: browserNetwork,
  sleep: (milliseconds, signal) =>
    new Promise((resolve, reject) => {
      if (signal.aborted) {
        reject(new DOMException("Aborted", "AbortError"));
        return;
      }
      const timer = setTimeout(() => {
        signal.removeEventListener("abort", onAbort);
        resolve();
      }, milliseconds);
      const onAbort = () => {
        clearTimeout(timer);
        reject(new DOMException("Aborted", "AbortError"));
      };
      signal.addEventListener("abort", onAbort, { once: true });
    }),
  random: Math.random,
  newKey: uuidv7,
};

let current: UploadServices = browserServices;

export function uploadServices(): UploadServices {
  return current;
}

/** Tests replace the transport, the clock and the network; `null` restores the browser's. */
export function setUploadServices(services: Partial<UploadServices> | null): void {
  current = services === null ? browserServices : { ...browserServices, ...services };
}
