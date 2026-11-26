import type { ReactNode } from "react";

export interface PageHeadingProps {
  children: ReactNode;
}

export function PageHeading({ children }: PageHeadingProps) {
  return <h1>{children}</h1>;
}
