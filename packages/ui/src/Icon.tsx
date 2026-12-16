import {
  BookOpen,
  ChartLine,
  Check,
  CircleAlert,
  CircleCheck,
  ClipboardCheck,
  Copy,
  Dumbbell,
  Ellipsis,
  Headphones,
  House,
  Info,
  Languages,
  Library,
  LogOut,
  Mic,
  Monitor,
  MonitorSmartphone,
  Moon,
  NotebookPen,
  PenLine,
  Play,
  Plus,
  RefreshCw,
  SpellCheck,
  Sun,
  TriangleAlert,
  User,
  WifiOff,
  X,
} from "lucide-react";
import type { ComponentType } from "react";

const ICONS = {
  home: House,
  listening: Headphones,
  reading: BookOpen,
  writing: PenLine,
  speaking: Mic,
  exam: ClipboardCheck,
  vocabulary: Languages,
  grammar: SpellCheck,
  errorBook: NotebookPen,
  progress: ChartLine,
  library: Library,
  practice: Dumbbell,
  more: Ellipsis,
  account: User,
  devices: MonitorSmartphone,
  signOut: LogOut,
  info: Info,
  success: CircleCheck,
  warning: TriangleAlert,
  error: CircleAlert,
  offline: WifiOff,
  close: X,
  copy: Copy,
  copied: Check,
  refresh: RefreshCw,
  sun: Sun,
  moon: Moon,
  monitor: Monitor,
  add: Plus,
  play: Play,
} as const satisfies Record<string, ComponentType<{ size?: number; strokeWidth?: number }>>;

export type IconName = keyof typeof ICONS;
export const ICON_NAMES = Object.keys(ICONS) as IconName[];

export interface IconProps {
  name: IconName;
  size?: number;
  className?: string;
}

/** Decorative: the text next to an icon carries the meaning. */
export function Icon({ name, size = 20, className }: IconProps) {
  const Glyph = ICONS[name];
  return (
    <Glyph
      aria-hidden="true"
      focusable="false"
      size={size}
      strokeWidth={1.5}
      className={className === undefined ? "ui-icon" : `ui-icon ${className}`}
    />
  );
}
