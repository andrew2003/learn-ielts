import { OfflineBanner } from "@learn-ielts/ui";
import type { ReactNode } from "react";

export interface RoomLayoutProps {
  banner: ReactNode;
  header: ReactNode;
  children: ReactNode;
  footer: ReactNode;
  live: ReactNode;
  dialogs: ReactNode;
  phase: string;
}

/** The room has one `main`, a header with the clock and Exit, and no menu, switches or app bar. */
export function RoomLayout({
  banner,
  header,
  children,
  footer,
  live,
  dialogs,
  phase,
}: RoomLayoutProps) {
  return (
    <div className="room" data-phase={phase}>
      {banner}
      <header className="room__header">{header}</header>
      <main id="room-main" className="room__main" tabIndex={-1}>
        {children}
      </main>
      {footer === null ? null : <div className="room__footer">{footer}</div>}
      {live}
      {dialogs}
    </div>
  );
}

export { OfflineBanner };
