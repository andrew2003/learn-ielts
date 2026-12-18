import { useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";

import { useApi } from "../../api/context";
import { ApiError } from "../../api/errors";
import type { Profile, Versioned } from "../../api/profile";
import { uuidv7 } from "../../api/uuid";
import { profileBody } from "./profile-body";
import type { Touched } from "./profile-body";
import { PROFILE_KEY } from "./queries";

/**
 * Saves the touched fields of the profile. The PUT replaces, so it carries everything already chosen;
 * on a 412 the profile is read again and the same fields are applied once more.
 */
export function useSaveProfile() {
  const api = useApi();
  const queryClient = useQueryClient();

  return useCallback(
    async (touched: Touched): Promise<Profile> => {
      const read = async (fresh: boolean): Promise<Versioned<Profile>> => {
        const cached = queryClient.getQueryData<Versioned<Profile>>(PROFILE_KEY);
        if (!fresh && cached !== undefined) {
          return cached;
        }
        const loaded = await api.getProfile();
        queryClient.setQueryData(PROFILE_KEY, loaded);
        return loaded;
      };
      const send = async (base: Versioned<Profile>): Promise<Versioned<Profile>> =>
        api.saveProfile(profileBody(base.data, touched), base.etag, uuidv7());

      let saved: Versioned<Profile>;
      try {
        saved = await send(await read(false));
      } catch (error) {
        if (!(error instanceof ApiError) || error.status !== 412) {
          throw error;
        }
        saved = await send(await read(true));
      }
      queryClient.setQueryData(PROFILE_KEY, saved);
      return saved.data;
    },
    [api, queryClient],
  );
}
