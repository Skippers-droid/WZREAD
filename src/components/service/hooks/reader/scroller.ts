export function readerScroller(): HTMLElement {
  const main = document.querySelector('main');
  if (main instanceof HTMLElement) return main;
  const scrollingElement = document.scrollingElement;
  if (scrollingElement instanceof HTMLElement) return scrollingElement;
  return document.body;
}
