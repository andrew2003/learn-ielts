import { TransportError } from "./transport";
import type { PutPartInput, Transport } from "./transport";

export interface XhrLike {
  upload: { onprogress: ((event: ProgressEvent) => void) | null };
  onload: ((event: ProgressEvent) => void) | null;
  onerror: ((event: ProgressEvent) => void) | null;
  onabort: ((event: ProgressEvent) => void) | null;
  status: number;
  withCredentials: boolean;
  open: (method: string, url: string) => void;
  send: (body: Blob) => void;
  abort: () => void;
  getResponseHeader: (name: string) => string | null;
}

/** Sends one part straight to its pre-signed link: no cookie, no custom header. */
export function createXhrTransport(create: () => XhrLike = () => new XMLHttpRequest()): Transport {
  return {
    putPart: ({ url, blob, signal, onProgress }: PutPartInput) =>
      new Promise((resolve, reject) => {
        if (signal.aborted) {
          reject(new DOMException("Aborted", "AbortError"));
          return;
        }
        const request = create();
        request.withCredentials = false;
        request.upload.onprogress = (event) => {
          onProgress(event.loaded);
        };
        request.onload = () => {
          signal.removeEventListener("abort", onAbort);
          if (request.status >= 200 && request.status < 300) {
            const etag = request.getResponseHeader("ETag");
            resolve({ etag: etag === null || etag === "" ? null : etag });
          } else {
            reject(new TransportError(request.status));
          }
        };
        request.onerror = () => {
          signal.removeEventListener("abort", onAbort);
          reject(new TransportError(null));
        };
        request.onabort = () => {
          reject(new DOMException("Aborted", "AbortError"));
        };
        const onAbort = () => {
          request.abort();
        };
        signal.addEventListener("abort", onAbort, { once: true });
        request.open("PUT", url);
        request.send(blob);
      }),
  };
}
