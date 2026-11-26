import { Badge, Button, ConfirmDialog, EmptyState, LoadingState } from "@learn-ielts/ui";
import { useInfiniteQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import type { InfiniteData } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "react-router";

import { useApi } from "../../api/context";
import type { Device, DevicePage, Me } from "../../api/client";
import { ApiError } from "../../api/errors";
import { markSignedOut, useSession } from "../../api/session";
import { uuidv7 } from "../../api/uuid";
import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { useSettings } from "../../app/settings";
import { useToast } from "../../app/toast";

const DEVICES_KEY = ["devices"] as const;
const KNOWN_PLATFORMS = ["web", "desktop", "ios", "android"] as const;

function formatLastUsed(value: string, language: string, timeZone: string | undefined): string {
  const options: Intl.DateTimeFormatOptions = { dateStyle: "medium", timeStyle: "short" };
  if (timeZone !== undefined) {
    options.timeZone = timeZone;
  }
  try {
    return new Intl.DateTimeFormat(language, options).format(new Date(value));
  } catch {
    return new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(
      new Date(value),
    );
  }
}

type Pages = InfiniteData<DevicePage, string | null>;

export function DevicesPage() {
  const { t } = useTranslation("account");
  const api = useApi();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const { language } = useSettings();
  const me: Me | null | undefined = useSession().data;
  const [target, setTarget] = useState<Device | null>(null);
  const keys = useRef(new Map<string, string>());

  const devices = useInfiniteQuery({
    queryKey: DEVICES_KEY,
    initialPageParam: null as string | null,
    queryFn: ({ pageParam }) => api.listDevices(pageParam),
    getNextPageParam: (last) => (last.has_more ? last.next_cursor : undefined),
  });

  const removeRow = (deviceId: string) => {
    queryClient.setQueryData<Pages>(DEVICES_KEY, (old) =>
      old === undefined
        ? old
        : {
            ...old,
            pages: old.pages.map((page) => ({
              ...page,
              items: page.items.filter((device) => device.id !== deviceId),
            })),
          },
    );
  };

  const revoke = useMutation({
    mutationFn: async (device: Device) => {
      const existing = keys.current.get(device.id);
      const key = existing ?? uuidv7();
      keys.current.set(device.id, key);
      try {
        await api.revokeDevice(device.id, key);
        return "done" as const;
      } catch (error) {
        if (error instanceof ApiError && error.status === 404) {
          return "already" as const;
        }
        throw error;
      }
    },
    onSuccess: (outcome, device) => {
      keys.current.delete(device.id);
      setTarget(null);
      if (device.current) {
        markSignedOut(queryClient);
        void navigate("/login", { replace: true });
        return;
      }
      removeRow(device.id);
      toast(t(outcome === "done" ? "devices.done" : "devices.alreadyOut", { name: device.name }));
    },
    onError: () => {
      setTarget(null);
    },
  });

  const items = devices.data?.pages.flatMap((page) => page.items) ?? [];
  const seen = new Set<string>();
  const unique = items.filter((device) => {
    if (seen.has(device.id)) {
      return false;
    }
    seen.add(device.id);
    return true;
  });

  const platformLabel = (platform: string) =>
    t(
      `devices.platform.${(KNOWN_PLATFORMS as readonly string[]).includes(platform) ? platform : "other"}`,
    );

  return (
    <Page title={t("devices.title")}>
      <p>{t("devices.lead")}</p>
      {devices.isPending ? (
        <LoadingState
          label={t("states.loading", { ns: "app" })}
          retryLabel={t("states.retry", { ns: "app" })}
          onRetry={() => {
            void devices.refetch();
          }}
        />
      ) : null}
      {devices.isError && unique.length === 0 ? (
        <QueryError
          error={devices.error}
          onRetry={() => {
            void devices.refetch();
          }}
        />
      ) : null}
      {devices.isSuccess && unique.length === 0 ? (
        <EmptyState
          message={t("devices.empty")}
          action={
            <Link to="/account" className="ui-button ui-button--primary">
              {t("devices.back")}
            </Link>
          }
        />
      ) : null}
      {unique.length > 0 ? (
        <ul className="device-list" aria-label={t("devices.listLabel")}>
          {unique.map((device) => (
            <li key={device.id} className="device-row">
              <div>
                <p className="device-row__name">
                  {device.name}{" "}
                  {device.current ? <Badge tone="primary">{t("devices.current")}</Badge> : null}
                </p>
                <p className="device-row__meta">
                  {platformLabel(device.platform)} ·{" "}
                  {t("devices.lastUsed", {
                    date: formatLastUsed(device.last_used_at, language, me?.tz),
                  })}
                </p>
              </div>
              <Button
                variant="danger-text"
                onClick={() => {
                  setTarget(device);
                }}
              >
                {device.current ? t("devices.signOutThis") : t("devices.signOutOther")}
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      {revoke.isError ? (
        <QueryError
          error={revoke.error}
          onRetry={() => {
            setTarget(revoke.variables);
            revoke.mutate(revoke.variables);
          }}
        />
      ) : null}
      {devices.isError && unique.length > 0 ? (
        <QueryError
          error={devices.error}
          onRetry={() => {
            void devices.fetchNextPage();
          }}
        />
      ) : null}
      {devices.hasNextPage ? (
        <Button
          variant="secondary"
          loading={devices.isFetchingNextPage}
          onClick={() => {
            void devices.fetchNextPage();
          }}
        >
          {t("devices.loadMore")}
        </Button>
      ) : null}
      <ConfirmDialog
        open={target !== null}
        onOpenChange={(open) => {
          if (!open) {
            setTarget(null);
          }
        }}
        title={t("devices.confirmTitle")}
        description={
          target?.current === true
            ? t("devices.confirmCurrent")
            : t("devices.confirmOther", { name: target?.name ?? "" })
        }
        closeLabel={t("devices.closeDialog")}
        confirmLabel={t("devices.confirm")}
        cancelLabel={t("devices.cancel")}
        busy={revoke.isPending}
        danger
        onConfirm={() => {
          if (target !== null) {
            revoke.mutate(target);
          }
        }}
      />
    </Page>
  );
}
