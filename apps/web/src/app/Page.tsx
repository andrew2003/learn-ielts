import { PageHeading } from "@learn-ielts/ui";
import { useEffect, useRef } from "react";
import type { ReactNode } from "react";
import { useLocation } from "react-router";

import { APP_NAME } from "./app-name";

export interface PageProps {
  title: string;
  children?: ReactNode;
}

/** The h1 of a page: sets the tab title and, after a navigation, takes focus. */
export function Page({ title, children }: PageProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  const location = useLocation();
  const navigated = location.key !== "default";

  useEffect(() => {
    document.title = `${title} · ${APP_NAME}`;
  }, [title]);

  useEffect(() => {
    if (navigated) {
      heading.current?.focus();
    }
  }, [navigated, location.pathname]);

  return (
    <>
      <PageHeading ref={heading} focusable>
        {title}
      </PageHeading>
      {children}
    </>
  );
}
