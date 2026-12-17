/**
 * Scrolls `el` to the middle of its scroll box. Messages away from the screen have only an
 * estimated height (`content-visibility` in the chat), so the first jump can land beside the
 * message: it is repeated, a frame apart, until the message stays where it is.
 */
export async function centerInView(el: Element, tries = 6): Promise<void> {
  let last = Number.NaN;
  for (let i = 0; i < tries; i++) {
    el.scrollIntoView({ block: 'center' });
    await new Promise(requestAnimationFrame);
    const top = el.getBoundingClientRect().top;
    if (Math.abs(top - last) < 1) return;
    last = top;
  }
}
