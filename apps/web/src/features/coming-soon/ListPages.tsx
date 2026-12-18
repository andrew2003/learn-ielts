import { Badge, Button, Icon } from "@learn-ielts/ui";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { Page } from "../../app/Page";
import { QueryError } from "../../app/QueryError";
import { MORE_LINKS, PRACTICE_LINKS } from "../../app/nav-config";
import type { NavItem } from "../../app/nav-config";
import { useLogout } from "../auth/useLogout";

function LinkList({ entries }: { entries: readonly NavItem[] }) {
  const { t } = useTranslation("app");
  return (
    <ul className="link-list">
      {entries.map((entry) => (
        <li key={entry.path}>
          <Link to={entry.path} className="shell-link">
            <Icon name={entry.icon} />
            <span className="shell-link__label">{t(entry.labelKey)}</span>
            {entry.status === "soon" ? <Badge>{t("soon.badge")}</Badge> : null}
          </Link>
        </li>
      ))}
    </ul>
  );
}

export function PracticePage() {
  const { t } = useTranslation("app");
  return (
    <Page title={t("menu.practice")}>
      <p>{t("practice.lead")}</p>
      <LinkList entries={PRACTICE_LINKS} />
    </Page>
  );
}

export function MorePage() {
  const { t } = useTranslation("app");
  const logout = useLogout();
  return (
    <Page title={t("menu.more")}>
      <p>{t("more.lead")}</p>
      <LinkList entries={MORE_LINKS} />
      <ul className="link-list">
        <li>
          <Link to="/settings" className="shell-link">
            <Icon name="more" />
            <span className="shell-link__label">{t("menu.settings")}</span>
          </Link>
        </li>
        <li>
          <Link to="/account" className="shell-link">
            <Icon name="account" />
            <span className="shell-link__label">{t("menu.account")}</span>
          </Link>
        </li>
      </ul>
      <Button
        variant="secondary"
        loading={logout.isPending}
        onClick={() => {
          logout.mutate();
        }}
      >
        <Icon name="signOut" />
        {t("menu.signOut")}
      </Button>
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
