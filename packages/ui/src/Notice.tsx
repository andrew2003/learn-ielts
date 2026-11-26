import type { ReactNode } from "react";

import { Icon } from "./Icon";

export type NoticeKind = "info" | "success" | "warning" | "error";

export interface NoticeProps {
  kind: NoticeKind;
  children: ReactNode;
}

export function Notice({ kind, children }: NoticeProps) {
  return (
    <div className={`ui-notice ui-notice--${kind}`} data-kind={kind}>
      <Icon name={kind} className={`ui-notice__icon--${kind}`} />
      <div>{children}</div>
    </div>
  );
}
