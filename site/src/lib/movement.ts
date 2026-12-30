import { animate } from 'motion/mini';

export function move(element: Element | null, transform: string | string[]) {
  if (!element || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  animate(element, { transform }, { duration: 0.2, ease: 'easeOut' });
}
