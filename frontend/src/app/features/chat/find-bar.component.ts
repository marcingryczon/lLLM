import {
  Component,
  effect,
  ElementRef,
  input,
  OnDestroy,
  output,
  signal,
  viewChild,
  afterNextRender,
} from '@angular/core';
import { findRanges } from './find';
import { centerInView } from '../../core/scroll';
import { TranslatePipe } from '../../core/i18n/translate.pipe';

/** Names of the CSS highlights (styled with `::highlight()` in `styles/_search.scss`). */
const ALL = 'find';
const CURRENT = 'find-current';

/**
 * Ctrl+F bar over the conversation. Matches are painted with the CSS Custom Highlight API,
 * so the cached message HTML is never rewritten.
 */
@Component({
  selector: 'app-find-bar',
  imports: [TranslatePipe],
  templateUrl: './find-bar.component.html',
  styleUrl: './find-bar.component.scss',
})
export class FindBarComponent implements OnDestroy {
  /** Element holding the messages (`.msg-content` inside it is searched). */
  readonly root = input<HTMLElement | undefined>();
  /** Changes when the messages change, so the matches are found again. */
  readonly version = input<unknown>();
  readonly closed = output<void>();

  readonly query = signal('');
  readonly count = signal(0);
  readonly index = signal(0);
  private ranges: Range[] = [];
  private readonly box = viewChild<ElementRef<HTMLInputElement>>('box');

  constructor() {
    afterNextRender(() => this.focus());
    effect(() => {
      const query = this.query();
      const root = this.root();
      this.version();
      // after the messages are rendered
      setTimeout(() => this.search(root, query));
    });
  }

  focus(): void {
    const el = this.box()?.nativeElement;
    el?.focus();
    el?.select();
  }

  private lastQuery = '';

  private search(root: HTMLElement | undefined, query: string): void {
    this.ranges = root ? findRanges(root, query) : [];
    const fresh = query !== this.lastQuery;
    this.lastQuery = query;
    this.count.set(this.ranges.length);
    this.index.set(fresh ? 0 : Math.min(this.index(), Math.max(0, this.ranges.length - 1)));
    this.paint(fresh);
  }

  private paint(scroll: boolean): void {
    const highlights = typeof CSS !== 'undefined' ? CSS.highlights : undefined;
    if (!highlights) return;
    const current = this.ranges[this.index()];
    highlights.set(ALL, new Highlight(...this.ranges.filter((r) => r !== current)));
    highlights.set(CURRENT, current ? new Highlight(current) : new Highlight());
    if (scroll && current) {
      const el = current.startContainer.parentElement;
      if (el) void centerInView(el);
    }
  }

  step(by: number): void {
    const n = this.ranges.length;
    if (!n) return;
    this.index.set((this.index() + by + n) % n);
    this.paint(true);
  }

  onInput(value: string): void {
    this.query.set(value);
  }

  onKey(e: KeyboardEvent): void {
    if (e.key === 'Enter') {
      e.preventDefault();
      this.step(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Escape') {
      // the chat's own Esc (stop the reply) must not fire
      e.stopPropagation();
      this.closed.emit();
    }
  }

  ngOnDestroy(): void {
    if (typeof CSS === 'undefined' || !CSS.highlights) return;
    CSS.highlights.delete(ALL);
    CSS.highlights.delete(CURRENT);
  }
}
