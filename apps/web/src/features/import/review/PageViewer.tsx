import { Button, VisuallyHidden } from "@learn-ielts/ui";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { ApiError } from "../../../api/errors";
import { usePageLink } from "./use-page-link";

export const MIN_ZOOM = 50;
export const MAX_ZOOM = 400;
export const ZOOM_STEP = 50;
export const FIT_ZOOM = 100;
const REGION_SHARE = 0.7;
const MAX_REGION_ZOOM = 300;

export interface Region {
  question: number;
  page: number;
  bbox: readonly number[];
}

export interface PageViewerProps {
  importId: string;
  initialPage: number;
  /** The region of the selected question; `none` when it has no page region. */
  region: Region | "none" | null;
  /** Changes each time a question is picked, so the same question can be picked again. */
  tick: number;
  /** False while the viewer sits in a hidden tab: a hidden page has no size to centre on. */
  visible: boolean;
}

const clampZoom = (zoom: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
const percent = (fraction: number) => Math.round(fraction * 10000) / 100;

function prefersReducedMotion(): boolean {
  return (
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

export function PageViewer({ importId, initialPage, region, tick, visible }: PageViewerProps) {
  const { t } = useTranslation("import-review");
  const [page, setPage] = useState(initialPage);
  const [zoom, setZoom] = useState(FIT_ZOOM);
  const [lastPage, setLastPage] = useState<number | null>(null);
  const [loadedPage, setLoadedPage] = useState<number | null>(null);
  const loaded = loadedPage === page;
  const [broken, setBroken] = useState(false);
  const renewed = useRef(false);
  const scroller = useRef<HTMLDivElement>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const [centre, setCentre] = useState<{ x: number; y: number } | null>(null);
  const link = usePageLink(importId, page);
  const { refetch } = link;
  const url = link.data?.url;

  const regionNow = useRef(region);
  regionNow.current = region;
  useEffect(() => {
    const picked = regionNow.current;
    if (picked === null || picked === "none") {
      return;
    }
    const [x0 = 0, y0 = 0, x1 = 0, y1 = 0] = picked.bbox;
    const width = Math.max(x1 - x0, 0.01);
    setPage(picked.page);
    setZoom(clampZoom(Math.min(MAX_REGION_ZOOM, Math.round((REGION_SHARE / width) * 100))));
    setCentre({ x: (x0 + x1) / 2, y: (y0 + y1) / 2 });
  }, [tick]);

  useEffect(() => {
    setBroken(false);
    renewed.current = false;
  }, [page]);

  useEffect(() => {
    if (link.error instanceof ApiError && link.error.status === 404 && page > 1) {
      setLastPage(page - 1);
      setPage(page - 1);
    }
  }, [link.error, page]);

  useLayoutEffect(() => {
    const box = scroller.current;
    const holder = sheet.current;
    if (centre === null || box === null || holder === null || !loaded || !visible) {
      return;
    }
    const width = holder.offsetWidth;
    const height = holder.offsetHeight;
    if (width === 0 || height === 0) {
      return;
    }
    const left = Math.max(0, centre.x * width - box.clientWidth / 2);
    const top = Math.max(0, centre.y * height - box.clientHeight / 2);
    const behavior = prefersReducedMotion() ? "auto" : "smooth";
    if (typeof box.scrollTo === "function") {
      box.scrollTo({ left, top, behavior });
    }
    setCentre(null);
  }, [centre, zoom, page, loaded, visible]);

  const zoomBy = (delta: number) => {
    setZoom((current) => clampZoom(current + delta));
  };
  const zoomByRef = useRef(zoomBy);
  zoomByRef.current = zoomBy;

  useEffect(() => {
    const box = scroller.current;
    if (box === null) {
      return undefined;
    }
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey) {
        return;
      }
      event.preventDefault();
      zoomByRef.current(event.deltaY < 0 ? ZOOM_STEP : -ZOOM_STEP);
    };
    box.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      box.removeEventListener("wheel", onWheel);
    };
  }, []);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.metaKey || event.altKey) {
      return;
    }
    if (event.key === "+" || event.key === "=") {
      zoomBy(ZOOM_STEP);
    } else if (event.key === "-") {
      zoomBy(-ZOOM_STEP);
    } else if (event.key === "0") {
      setZoom(FIT_ZOOM);
    }
  };

  const onImageError = () => {
    if (!renewed.current) {
      renewed.current = true;
      void refetch();
      return;
    }
    setBroken(true);
  };

  const showRegion = region !== null && region !== "none" && region.page === page;
  const [rx0 = 0, ry0 = 0, rx1 = 0, ry1 = 0] = showRegion ? region.bbox : [];
  const printed = link.data?.printed_number ?? null;
  const loadFailed =
    broken ||
    (link.isError && !(link.error instanceof ApiError && link.error.status === 404 && page > 1));

  return (
    <section className="review-viewer" aria-label={t("viewer.title")}>
      <div className="review-viewer__bar">
        <Button
          variant="secondary"
          disabled={page <= 1}
          onClick={() => {
            setPage(page - 1);
          }}
        >
          {t("viewer.previous")}
        </Button>
        <span className="review-viewer__label" role="status">
          {printed === null
            ? t("viewer.pageLabel", { page })
            : t("viewer.pageLabelPrinted", { page, printed })}
        </span>
        <Button
          variant="secondary"
          disabled={lastPage !== null && page >= lastPage}
          onClick={() => {
            setPage(page + 1);
          }}
        >
          {t("viewer.next")}
        </Button>
        <Button
          variant="secondary"
          disabled={zoom <= MIN_ZOOM}
          onClick={() => {
            zoomBy(-ZOOM_STEP);
          }}
        >
          {t("viewer.zoomOut")}
        </Button>
        <span className="review-viewer__zoom">{t("viewer.zoomValue", { zoom })}</span>
        <Button
          variant="secondary"
          disabled={zoom >= MAX_ZOOM}
          onClick={() => {
            zoomBy(ZOOM_STEP);
          }}
        >
          {t("viewer.zoomIn")}
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            setZoom(FIT_ZOOM);
          }}
        >
          {t("viewer.fit")}
        </Button>
      </div>
      {region === "none" ? (
        <p className="review-viewer__note" role="status">
          {t("viewer.noRegion")}
        </p>
      ) : null}
      <div
        ref={scroller}
        className="review-viewer__scroll"
        role="region"
        aria-label={t("viewer.scroll")}
        tabIndex={0}
        onKeyDown={onKeyDown}
      >
        {loadFailed ? (
          <div className="review-viewer__failed" role="alert">
            <p>{t("viewer.failed")}</p>
            <Button
              variant="secondary"
              onClick={() => {
                setBroken(false);
                renewed.current = false;
                void refetch();
              }}
            >
              {t("viewer.retry")}
            </Button>
          </div>
        ) : (
          <div ref={sheet} className="review-viewer__sheet" style={{ width: `${String(zoom)}%` }}>
            {url === undefined ? (
              <p className="review-viewer__note">{t("viewer.loading")}</p>
            ) : (
              <img
                src={url}
                alt={t("viewer.alt", { page })}
                draggable={false}
                onLoad={() => {
                  renewed.current = false;
                  setLoadedPage(page);
                }}
                onError={onImageError}
              />
            )}
            {showRegion ? (
              <>
                <div
                  className="review-viewer__region"
                  aria-hidden="true"
                  data-testid="page-region"
                  style={{
                    left: `${String(percent(rx0))}%`,
                    top: `${String(percent(ry0))}%`,
                    width: `${String(percent(rx1 - rx0))}%`,
                    height: `${String(percent(ry1 - ry0))}%`,
                  }}
                />
                <VisuallyHidden>{t("viewer.regionOf", { n: region.question })}</VisuallyHidden>
              </>
            ) : null}
          </div>
        )}
      </div>
    </section>
  );
}
