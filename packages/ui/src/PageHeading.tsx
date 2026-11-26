import type { ReactNode, Ref } from "react";

export interface PageHeadingProps {
  children: ReactNode;
  ref?: Ref<HTMLHeadingElement>;
  focusable?: boolean;
}

export function PageHeading({ children, ref, focusable = false }: PageHeadingProps) {
  return (
    <h1 ref={ref} tabIndex={focusable ? -1 : undefined}>
      {children}
    </h1>
  );
}
