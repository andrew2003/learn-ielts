export interface HorizontalBox {
  left: number;
  right: number;
}

const TOLERANCE_PX = 1;

/** True when two neighbouring bar items overlap by more than rounding noise. */
export function barItemsCollide(boxes: readonly HorizontalBox[]): boolean {
  const sorted = [...boxes].sort((a, b) => a.left - b.left);
  return sorted.some((box, index) => {
    const next = sorted[index + 1];
    return next !== undefined && box.right - next.left > TOLERANCE_PX;
  });
}

/** True when any label is wider than its own item, so its text runs into a neighbour. */
export function labelsOverflowTheirItems(items: Iterable<Element>): boolean {
  return Array.from(items).some((item) => {
    const label = item.querySelector(".shell-link__label");
    return label !== null && label.scrollWidth > item.clientWidth;
  });
}

/** Measures the phone bar in a real browser; `false` when the bar is not shown. */
export function measureBarCollision(root: Document = document): boolean {
  const items = Array.from(root.querySelectorAll(".shell__bar li"));
  const first = items[0];
  if (first === undefined || first.getBoundingClientRect().width === 0) {
    return false;
  }
  const boxes = items.map((item) => item.getBoundingClientRect());
  return barItemsCollide(boxes) || labelsOverflowTheirItems(items);
}
