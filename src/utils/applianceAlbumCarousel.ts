export const APPLIANCE_HOME_ALBUM_LIMIT = 10;

export interface CarouselNavigation {
  overflow: boolean;
  start: boolean;
  end: boolean;
}

export function carouselNavigation(scrollLeft: number, clientWidth: number, scrollWidth: number): CarouselNavigation {
  const maximum = Math.max(0, scrollWidth - clientWidth);
  return { overflow: maximum > 1, start: scrollLeft <= 1, end: scrollLeft >= maximum - 1 };
}

export function carouselStep(cardWidth: number, gap: number): number {
  return Math.max(0, cardWidth) + Math.max(0, gap);
}
