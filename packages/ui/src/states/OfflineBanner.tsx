import type { ReactNode } from "react";

import { Icon } from "../Icon";

export function OfflineBanner({ children }: { children: ReactNode }) {
  return (
    <div className="ui-offline-banner" role="status" data-state="offline">
      <Icon name="offline" size={16} />
      <span>{children}</span>
    </div>
  );
}
