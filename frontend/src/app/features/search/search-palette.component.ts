import {
  Component,
  ElementRef,
  OnDestroy,
  OnInit,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { Router } from '@angular/router';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import type { Session } from '../../core/types';
import { countLabel, roleLabel, whenLabel } from './search';
import { TranslatePipe } from '../../core/i18n/translate.pipe';

/** One line of the window: a recent conversation or a search hit. */
interface Row {
  key: string;
  sessionId: string;
  title: string;
  /** `null` = the whole conversation (recent, or its title matched). */
  messageId: number | null;
  role: string;
  before: string;
  matched: string;
  after: string;
  at: number;
}

/** Recent conversations shown before anything is typed. */
const RECENT = 8;
/** Pause after typing before asking the backend. */
const DEBOUNCE_MS = 120;

/**
 * Ctrl+K: search in every conversation (mockup "Szukaj w rozmowach v8"). Results are titles and
 * single messages (`search_messages`); ↓/↑ move, Enter opens the conversation at that message,
 * Esc closes. Focus goes back where it was when the window closes.
 */
@Component({
  selector: 'app-search-palette',
  imports: [TranslatePipe],
  standalone: true,
  templateUrl: './search-palette.component.html',
  styleUrl: './search-palette.component.scss',
})
export class SearchPaletteComponent implements OnInit, OnDestroy {
  private readonly tauri = inject(TauriService);
  private readonly state = inject(AppState);
  private readonly router = inject(Router);
  private readonly input = viewChild.required<ElementRef<HTMLInputElement>>('input');
  private readonly closeBtn = viewChild.required<ElementRef<HTMLButtonElement>>('closeBtn');
  private readonly returnFocus = document.activeElement as HTMLElement | null;

  readonly query = signal('');
  readonly active = signal(0);
  private readonly sessions = signal<Session[]>([]);
  private readonly results = signal<{ query: string; rows: Row[]; total: number } | null>(null);
  private timer: ReturnType<typeof setTimeout> | undefined;
  private seq = 0;

  readonly searching = computed(() => this.query().trim() !== '');
  readonly rows = computed<Row[]>(() => {
    if (!this.searching()) {
      return this.sessions()
        .slice(0, RECENT)
        .map((s) => ({
          key: s.id,
          sessionId: s.id,
          title: s.title,
          messageId: null,
          role: '',
          before: '',
          matched: '',
          after: '',
          at: s.updatedAt,
        }));
    }
    const r = this.results();
    return r && r.query === this.query().trim() ? r.rows : [];
  });
  /** No match for the query on screen (not while the answer is still on its way). */
  readonly empty = computed(
    () =>
      this.searching() && this.results()?.query === this.query().trim() && this.rows().length === 0,
  );
  readonly count = computed(() => {
    const r = this.results();
    return this.searching() && r && r.query === this.query().trim()
      ? countLabel(r.rows.length, r.total)
      : '';
  });
  readonly activeId = computed(() => (this.rows().length ? `palette-opt-${this.active()}` : null));

  readonly roleLabel = roleLabel;
  readonly when = (ms: number) => whenLabel(ms);

  async ngOnInit(): Promise<void> {
    setTimeout(() => this.input().nativeElement.focus());
    try {
      const all = await this.tauri.listSessions();
      this.sessions.set([...all].sort((a, b) => b.updatedAt - a.updatedAt));
    } catch {
      // no list: searching still works
    }
  }

  ngOnDestroy(): void {
    clearTimeout(this.timer);
    if (this.returnFocus?.isConnected) this.returnFocus.focus();
  }

  onInput(value: string): void {
    this.query.set(value);
    this.active.set(0);
    clearTimeout(this.timer);
    const q = value.trim();
    if (!q) return;
    const mine = ++this.seq;
    this.timer = setTimeout(async () => {
      try {
        const found = await this.tauri.searchMessages(q);
        if (mine !== this.seq) return; // a newer query is on its way
        const rows = found.hits.map((h) => ({ ...h, key: `${h.sessionId}:${h.messageId ?? 't'}` }));
        this.results.set({ query: q, rows, total: found.total });
        this.active.set(0);
      } catch {
        if (mine === this.seq) this.results.set({ query: q, rows: [], total: 0 });
      }
    }, DEBOUNCE_MS);
  }

  onKey(e: KeyboardEvent): void {
    const n = this.rows().length;
    switch (e.key) {
      case 'Escape':
        e.preventDefault();
        e.stopPropagation();
        this.close();
        break;
      case 'ArrowDown':
      case 'ArrowUp':
        e.preventDefault();
        if (n) this.active.set((this.active() + (e.key === 'ArrowDown' ? 1 : n - 1)) % n);
        this.scrollActive();
        break;
      case 'Enter': {
        const row = this.rows()[this.active()];
        if (row && e.target === this.input().nativeElement) {
          e.preventDefault();
          this.open(row);
        }
        break;
      }
      case 'Tab': {
        // Focus stays in the window: the field and "Zamknij".
        const input = this.input().nativeElement;
        const close = this.closeBtn().nativeElement;
        e.preventDefault();
        (document.activeElement === input ? close : input).focus();
        break;
      }
    }
  }

  open(row: Row): void {
    const session = this.sessions().find((s) => s.id === row.sessionId);
    if (session) this.state.openSession(session, row.messageId);
    else this.state.setSessionId(row.sessionId);
    void this.router.navigate(['/chat']);
    this.close();
  }

  close(): void {
    this.state.closeSearch();
  }

  private scrollActive(): void {
    setTimeout(() =>
      document.getElementById(`palette-opt-${this.active()}`)?.scrollIntoView({ block: 'nearest' }),
    );
  }
}
