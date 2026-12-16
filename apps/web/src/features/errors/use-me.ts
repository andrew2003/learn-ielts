import { useSession } from "../../api/session";

/** The signed-in learner, for the time zone. */
export function useMe() {
  return useSession().data;
}
