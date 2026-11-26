import { createContext, useContext } from "react";
import type { ReactNode } from "react";

import type { ApiClient } from "./client";

const ApiContext = createContext<ApiClient | null>(null);

export function ApiProvider({ api, children }: { api: ApiClient; children: ReactNode }) {
  return <ApiContext value={api}>{children}</ApiContext>;
}

export function useApi(): ApiClient {
  const value = useContext(ApiContext);
  if (value === null) {
    throw new Error("useApi needs an ApiProvider above it.");
  }
  return value;
}
