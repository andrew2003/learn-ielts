import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import { SegmentPlayer } from "./segment-player";
import type { PartLink, PlayerEnv } from "./segment-player";

export interface UseSegmentPlayerOptions {
  links: PartLink[] | undefined;
  /** Asks for fresh links; used once when an audio element fails. */
  refetchLinks?: () => Promise<PartLink[] | undefined>;
  env?: PlayerEnv;
}

export function useSegmentPlayer({ links, refetchLinks, env }: UseSegmentPlayerOptions) {
  const refetchRef = useRef(refetchLinks);
  refetchRef.current = refetchLinks;
  const retried = useRef(false);
  const [player] = useState(
    () =>
      new SegmentPlayer(env, () => {
        const refetch = refetchRef.current;
        if (retried.current || refetch === undefined) {
          return;
        }
        retried.current = true;
        void refetch().then((fresh) => {
          if (fresh !== undefined) {
            player.load(fresh);
          }
        });
      }),
  );
  useEffect(() => {
    player.activate();
    const onHide = () => {
      if (document.visibilityState === "hidden") {
        player.pause();
      }
    };
    document.addEventListener("visibilitychange", onHide);
    return () => {
      document.removeEventListener("visibilitychange", onHide);
      player.dispose();
    };
  }, [player]);
  useEffect(() => {
    if (links !== undefined) {
      player.load(links);
      retried.current = false;
    }
  }, [player, links]);
  const state = useSyncExternalStore(
    (listener) => player.onChange(listener),
    () => player.state,
  );
  return { player, state };
}
