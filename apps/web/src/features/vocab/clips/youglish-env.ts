/** The one place that talks to YouGlish. Its script is added only after the learner asks. */
export const WIDGET_SRC = "https://youglish.com/public/emb/widget.js";

/** Component ids of the widget documentation: caption 8, speed 16, control buttons 64. */
export const COMPONENTS = 8 + 16 + 64;

export interface YouGlishWidgetOptions {
  components: number;
  width?: number;
}

export interface YouGlishWidget {
  fetch: (query: string, language: string, accent?: string) => void;
  close: () => void;
}

export interface YouGlishApi {
  Widget: new (target: string, options: YouGlishWidgetOptions) => YouGlishWidget;
}

declare global {
  interface Window {
    YG?: YouGlishApi;
    onYouglishAPIReady?: () => void;
  }
}

export const youglishEnv = {
  /** An installed web app is not a browser for YouGlish's rules. */
  standalone: (): boolean =>
    window.matchMedia("(display-mode: standalone)").matches ||
    (navigator as { standalone?: boolean }).standalone === true,
  shortSide: (): number => Math.min(window.screen.width, window.screen.height),
  inject: (script: HTMLScriptElement): void => {
    document.head.appendChild(script);
  },
  timeoutMs: 10_000,
};

let loading: Promise<YouGlishApi> | null = null;

export function resetYouGlish(): void {
  loading = null;
}

/** Adds the script once a page; a failed load can be tried again. */
export function loadYouGlish(): Promise<YouGlishApi> {
  loading ??= new Promise((resolve, reject) => {
    const script = document.createElement("script");
    script.src = WIDGET_SRC;
    script.async = true;
    const fail = () => {
      clearTimeout(timer);
      script.remove();
      loading = null;
      reject(new Error("YouGlish did not load."));
    };
    const timer = setTimeout(fail, youglishEnv.timeoutMs);
    window.onYouglishAPIReady = () => {
      clearTimeout(timer);
      if (window.YG === undefined) {
        fail();
      } else {
        resolve(window.YG);
      }
    };
    script.onerror = fail;
    youglishEnv.inject(script);
  });
  return loading;
}
