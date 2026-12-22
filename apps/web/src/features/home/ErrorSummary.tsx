import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useApi } from "../../api/context";
import { QueryError } from "../../app/QueryError";
import { useOnlineStatus } from "../../app/useOnlineStatus";
import { PatternName } from "../errors/PatternParts";
import { detailPath } from "../errors/paths";

export function ErrorSummary() {
  const { t } = useTranslation("home");
  const api = useApi();
  const online = useOnlineStatus();
  const patterns = useQuery({
    queryKey: ["home-error-patterns"],
    queryFn: () => api.listErrorPatterns({ tab: "to_fix", limit: 3 }, null),
  });
  return (
    <section aria-labelledby="home-errors">
      <h2 id="home-errors">{t("errors.title")}</h2>
      {patterns.data !== undefined ? (
        patterns.data.items.length === 0 ? (
          <p>{t("errors.none")}</p>
        ) : (
          <ul>
            {patterns.data.items.slice(0, 3).map((pattern) => (
              <li key={pattern.id}>
                <Link to={detailPath(pattern.id)}>
                  <PatternName pattern={pattern} />
                </Link>
              </li>
            ))}
          </ul>
        )
      ) : !online ? (
        <p role="status">{t("errors.offline")}</p>
      ) : patterns.isError ? (
        <QueryError error={patterns.error} onRetry={() => void patterns.refetch()} />
      ) : (
        <p role="status">{t("loading")}</p>
      )}
      <p>
        <Link to="/error-book">{t("errors.all")}</Link>
      </p>
    </section>
  );
}
