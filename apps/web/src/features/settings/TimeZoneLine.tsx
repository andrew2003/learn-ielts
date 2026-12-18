import { Button } from "@learn-ielts/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useApi } from "../../api/context";
import { ME_KEY, useSession } from "../../api/session";
import { uuidv7 } from "../../api/uuid";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";

function deviceZone(): string | null {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone;
  } catch {
    return null;
  }
}

/** The account's time zone; offers this device's zone when it differs and never changes it alone. */
export function TimeZoneLine() {
  const { t } = useTranslation("settings");
  const api = useApi();
  const queryClient = useQueryClient();
  const online = useOnlineStatus();
  const me = useSession().data ?? null;
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const device = deviceZone();
  if (me === null) {
    return null;
  }
  const differs = device !== null && device !== me.tz;
  return (
    <div className="settings-row">
      <p>{t("timeZone.current", { zone: me.tz })}</p>
      {differs ? (
        <Button
          variant="secondary"
          disabled={!online}
          loading={saving}
          onClick={() => {
            setSaving(true);
            setError(null);
            api
              .updateMe({ tz: device }, uuidv7())
              .then((updated) => {
                queryClient.setQueryData(ME_KEY, updated);
              })
              .catch((failure: unknown) => {
                setError(failure);
              })
              .finally(() => {
                setSaving(false);
              });
          }}
        >
          {t("timeZone.useDevice", { zone: device })}
        </Button>
      ) : null}
      {error === null ? null : <QueryError error={error} />}
    </div>
  );
}
