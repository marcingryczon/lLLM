import { Component, computed, input, output, signal } from '@angular/core';
import type { ProcessInfo } from '../../../core/types';

/** "12 s", "3 min", "1 h 5 min". */
export function elapsedLabel(ms: number): string {
  const s = Math.floor(ms / 1000);
  if (s < 60) return `${s} s`;
  const min = Math.floor(s / 60);
  return min < 60 ? `${min} min` : `${Math.floor(min / 60)} h ${min % 60} min`;
}

/** "p1 · działa 3 min · D:\Projekt" / "p3 · zakończony, kod wyjścia 1". */
export function processMeta(p: ProcessInfo): string {
  const state = p.running
    ? `działa ${elapsedLabel(p.elapsedMs)}`
    : `zakończony, kod wyjścia ${p.exitCode ?? '?'}`;
  return [p.id, state, p.running ? p.cwd : null].filter(Boolean).join(' · ');
}

function count(n: number, one: string, few: string, many: string): string {
  const word =
    n === 1 ? one : [2, 3, 4].includes(n % 10) && ![12, 13, 14].includes(n % 100) ? few : many;
  return `${n} ${word}`;
}

/**
 * The chat's background processes (`Menu · Procesy w tle` mockup): a composer chip "Procesy n"
 * (only when the session has processes) and a panel with each process, its last output line and
 * "Zatrzymaj". The parent loads the list and stops processes.
 */
@Component({
  selector: 'app-processes-menu',
  host: { class: 'processes-menu' },
  template: `
    @if (processes().length) {
      <button
        type="button"
        class="web-chip procs-chip"
        aria-haspopup="dialog"
        [attr.aria-expanded]="open()"
        [attr.aria-label]="'Procesy w tle: ' + summary()"
        [title]="'Procesy w tle uruchomione przez agenta — ' + summary()"
        (click)="toggle()"
      >
        <span class="dot" [class.live]="running() > 0" aria-hidden="true"></span>
        <span class="chip-label">Procesy</span> {{ running() || processes().length }}
      </button>
      @if (open()) {
        <div class="backdrop" (click)="setOpen(false)"></div>
        <div
          class="panel"
          role="dialog"
          aria-label="Procesy w tle"
          (keydown.escape)="close($event)"
        >
          <div class="head">
            <span>Procesy w tle</span
            ><span>{{
              running() ? count(running(), 'działa', 'działają', 'działa') : 'nic nie działa'
            }}</span>
          </div>
          <ul>
            @for (p of processes(); track p.id) {
              <li [class.failed]="!p.running && p.exitCode !== 0">
                <span class="dot" [class.live]="p.running" aria-hidden="true"></span>
                <div class="text">
                  <code class="cmd">{{ p.command }}</code>
                  <span class="meta">{{ meta(p) }}</span>
                  @if (p.lastLine) {
                    <code class="last">{{ p.lastLine }}</code>
                  }
                </div>
                @if (p.running) {
                  <button
                    type="button"
                    class="stop"
                    [attr.aria-label]="'Zatrzymaj ' + p.command"
                    (click)="stop.emit(p.id)"
                  >
                    Zatrzymaj
                  </button>
                }
              </li>
            }
          </ul>
          <p class="foot">
            Uruchamia je agent (start_process). Kończą się przy usunięciu rozmowy i zamknięciu
            aplikacji.
          </p>
        </div>
      }
    }
  `,
  styles: `
    :host {
      position: relative;
      display: inline-flex;
    }
    .procs-chip {
      gap: 6px;
    }
    .dot {
      flex-shrink: 0;
      width: 7px;
      height: 7px;
      border-radius: 50%;
      background: var(--text-muted);
    }
    .dot.live {
      background: var(--ok);
    }
    .failed .dot {
      background: var(--danger);
    }
    .backdrop {
      position: fixed;
      inset: 0;
      z-index: 29;
    }
    .panel {
      position: absolute;
      bottom: calc(100% + 6px);
      left: 0;
      z-index: 30;
      width: min(380px, calc(100vw - 48px));
      padding: 6px;
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: 10px;
      box-shadow: var(--shadow);
    }
    .head {
      display: flex;
      justify-content: space-between;
      padding: 4px 8px 6px;
      font-size: 11px;
      color: var(--text-muted);
    }
    .head span:first-child {
      font-weight: 600;
      letter-spacing: 0.06em;
      text-transform: uppercase;
    }
    ul {
      margin: 0;
      padding: 0;
      list-style: none;
      max-height: 320px;
      overflow-y: auto;
    }
    li {
      display: flex;
      align-items: flex-start;
      gap: 10px;
      padding: 8px;
      border-radius: 6px;
    }
    li:hover {
      background: var(--bg-raised);
    }
    li .dot {
      width: 8px;
      height: 8px;
      margin-top: 5px;
    }
    .text {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 3px;
    }
    code {
      font-family: var(--font-code);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .cmd {
      font-size: 12.5px;
      color: var(--text-primary);
    }
    .meta {
      font-size: 11.5px;
      color: var(--text-muted);
      overflow-wrap: anywhere;
    }
    .last {
      font-size: 11px;
      color: var(--text-secondary);
    }
    .stop {
      flex-shrink: 0;
      padding: 3px 8px;
      font: inherit;
      font-size: 12px;
      color: var(--text-secondary);
      background: none;
      border: 1px solid var(--border);
      border-radius: 6px;
      cursor: pointer;
    }
    .stop:hover {
      color: var(--danger);
      border-color: var(--danger);
    }
    .foot {
      margin: 4px 0 0;
      padding: 6px 8px 2px;
      border-top: 1px solid var(--border);
      font-size: 11.5px;
      color: var(--text-muted);
    }
  `,
})
export class ProcessesMenuComponent {
  readonly processes = input<ProcessInfo[]>([]);
  /** Id of the process to stop. */
  readonly stop = output<string>();
  /** The panel opened / closed (the parent refreshes the list while it is open). */
  readonly openChange = output<boolean>();

  readonly open = signal(false);
  readonly running = computed(() => this.processes().filter((p) => p.running).length);
  readonly summary = computed(() => {
    const n = this.running();
    return n
      ? count(n, 'działa', 'działają', 'działa')
      : count(this.processes().length, 'zakończony', 'zakończone', 'zakończonych');
  });
  readonly meta = processMeta;
  readonly count = count;

  toggle(): void {
    this.setOpen(!this.open());
  }

  setOpen(open: boolean): void {
    this.open.set(open);
    this.openChange.emit(open);
  }

  /** Esc closes the panel only (not the reply in the chat). */
  close(event: Event): void {
    event.stopPropagation();
    this.setOpen(false);
  }
}
