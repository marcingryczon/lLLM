/** What the keyboard hints call the modifier of our shortcuts: Cmd on macOS, Ctrl elsewhere. */
export type ModKey = 'Cmd' | 'Ctrl';

const keyFor = (agent: string): ModKey => (/Mac/.test(agent) ? 'Cmd' : 'Ctrl');

let current = keyFor(typeof navigator === 'undefined' ? '' : navigator.userAgent);

/** Tests replace the system the window runs on. */
export function setPlatform(agent: string): void {
  current = keyFor(agent);
}

export function modKey(): ModKey {
  return current;
}
