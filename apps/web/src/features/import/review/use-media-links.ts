import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";

import type { MediaLink } from "../../../api/content";
import { useApi } from "../../../api/context";
import { uuidv7 } from "../../../api/uuid";
import { usableFor, useRenewal } from "./use-page-link";

function firstToExpire(links: readonly MediaLink[]): string | undefined {
  return links.map((link) => link.expires_at).sort()[0];
}

/** Links to the audio files of one part, asked for together and renewed before they die. */
export function useMediaLinks(importId: string, part: number, fileIds: readonly string[]) {
  const api = useApi();
  const query = useQuery({
    queryKey: ["media-links", importId, part, fileIds.join(",")],
    enabled: fileIds.length > 0,
    retry: false,
    queryFn: () =>
      api.createMediaLinks(
        fileIds.map((id) => ({ type: "audio" as const, id })),
        uuidv7(),
      ),
    staleTime: (found) => {
      const soonest = found.state.data === undefined ? undefined : firstToExpire(found.state.data);
      return soonest === undefined ? 0 : usableFor(Date.parse(soonest) - found.state.dataUpdatedAt);
    },
  });
  const links = query.data;
  useRenewal(
    links === undefined ? undefined : firstToExpire(links),
    query.dataUpdatedAt,
    query.refetch,
  );
  const urls = useMemo(
    () =>
      new Map(
        links === undefined
          ? []
          : fileIds.flatMap((id, index) => (links[index] ? [[id, links[index].url] as const] : [])),
      ),
    [links, fileIds],
  );
  return { urls, query };
}
