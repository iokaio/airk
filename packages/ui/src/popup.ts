// SPDX-License-Identifier: Apache-2.0
/** Open a nonmodal popup in the top layer and keep it within the visible host. */
export function openPopup(popup: HTMLElement, anchor: HTMLElement | null, dismiss: () => void, align: 'end' | 'stretch' = 'end'): () => void {
  const view = popup.ownerDocument.defaultView!;
  const viewport = view.visualViewport;
  const gap = 4;
  popup.showPopover();

  const fit = () => {
    const width = viewport?.width ?? view.innerWidth, height = viewport?.height ?? view.innerHeight;
    const left = viewport?.offsetLeft ?? 0, top = viewport?.offsetTop ?? 0;
    const right = left + width, bottom = top + height;
    const at = anchor?.getBoundingClientRect();
    if (anchor && (!anchor.isConnected || !anchor.getClientRects().length || !at ||
      at.bottom <= top || at.top >= bottom || at.right <= left || at.left >= right)) {
      dismiss();
      return;
    }

    popup.style.maxWidth = Math.max(0, width - 2 * gap) + 'px';
    if (align === 'stretch' && at) popup.style.width = at.width + 'px';
    popup.style.maxHeight = '';
    const size = popup.getBoundingClientRect();
    const start = (at?.bottom ?? top) + gap;
    const below = Math.max(0, bottom - start - gap);
    const anchorTop = at?.top ?? top;
    const above = Math.max(0, anchorTop - top - 2 * gap);
    const raise = size.height > below && above > below;
    const available = raise ? above : below;
    popup.style.maxHeight = Math.min(available, size.height) + 'px';
    const x = align === 'stretch' && at ? at.left : (at?.right ?? right - gap) - size.width;
    popup.style.left = Math.max(left + gap, Math.min(x, right - gap - size.width)) + 'px';
    popup.style.top = (raise ? anchorTop - gap - Math.min(available, size.height) : start) + 'px';
  };
  fit();
  const size = new ResizeObserver(fit);
  const visible = new IntersectionObserver(([entry]) => { if (entry && !entry.isIntersecting) dismiss(); });
  if (anchor) { size.observe(anchor); visible.observe(anchor); }
  const scroll = (event: Event) => { if (!(event.target instanceof Node) || !popup.contains(event.target)) fit(); };
  view.addEventListener('resize', fit);
  view.addEventListener('scroll', scroll, true);
  viewport?.addEventListener('resize', fit);
  viewport?.addEventListener('scroll', fit);
  return () => {
    size.disconnect();
    visible.disconnect();
    view.removeEventListener('resize', fit);
    view.removeEventListener('scroll', scroll, true);
    viewport?.removeEventListener('resize', fit);
    viewport?.removeEventListener('scroll', fit);
    if (popup.matches(':popover-open')) popup.hidePopover();
  };
}
