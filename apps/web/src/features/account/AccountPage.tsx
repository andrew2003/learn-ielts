import { Badge, Button, CheckboxField, Icon } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useSession } from "../../api/session";
import { Page } from "../../app/Page";
import { useSettings } from "../../app/settings";
import { QueryError } from "../../app/QueryError";
import { useLogout } from "../auth/useLogout";

export function AccountPage() {
  const { t } = useTranslation("account");
  const session = useSession();
  const logout = useLogout();
  const { shortcuts, setShortcuts } = useSettings();
  const me = session.data;
  return (
    <Page title={t("title")}>
      {me === null || me === undefined ? null : (
        <dl className="detail-list">
          <dt>{t("email")}</dt>
          <dd>{me.email}</dd>
          <dt>{t("displayName")}</dt>
          <dd>{me.display_name ?? t("none")}</dd>
          <dt>{t("roles")}</dt>
          <dd className="badge-row">
            {me.roles.map((role) => (
              <Badge key={role} tone="primary">
                {t(`role.${role}`)}
              </Badge>
            ))}
          </dd>
          <dt>{t("timeZone")}</dt>
          <dd>{me.tz}</dd>
        </dl>
      )}
      <CheckboxField
        label={t("shortcuts")}
        hint={t("shortcutsHint")}
        checked={shortcuts}
        onChange={(event) => {
          setShortcuts(event.target.checked);
        }}
      />
      <p className="button-row">
        <Link to="/account/devices" className="ui-button ui-button--secondary">
          <Icon name="devices" />
          {t("devicesLink")}
        </Link>
        <Button
          variant="secondary"
          loading={logout.isPending}
          onClick={() => {
            logout.mutate();
          }}
        >
          <Icon name="signOut" />
          {t("signOut")}
        </Button>
      </p>
      {logout.dialog}
      {logout.isError ? (
        <QueryError
          error={logout.error}
          onRetry={() => {
            logout.mutate();
          }}
        />
      ) : null}
    </Page>
  );
}
