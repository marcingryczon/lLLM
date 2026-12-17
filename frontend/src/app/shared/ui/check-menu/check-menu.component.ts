import { Component, computed, input, output, signal } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import type { ProjectCheck } from '../../../core/types';

/**
 * "Sprawdzanie po zmianach": a section of the folders panel with the project's check command, run
 * by the app after the agent's edits. The parent loads and saves it (`saved`).
 */
@Component({
  selector: 'app-check-menu',
  imports: [TranslatePipe],
  template: `
    <button
      type="button"
      class="pop-pick"
      [attr.aria-expanded]="open()"
      [title]="active() ? check().command : ''"
      (click)="toggle()"
    >
      <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
        <path d="m9 11 3 3L22 4M21 12v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11" />
      </svg>
      <span>{{ 'check.title' | t }}</span>
      <span class="pop-value">{{ active() ? check().command : ('check.off' | t) }}</span>
      <svg class="pop-turn" viewBox="0 0 24 24" width="12" height="12" aria-hidden="true">
        <path d="m6 9 6 6 6-6" />
      </svg>
    </button>
    @if (open()) {
      <div class="panel" role="group" [attr.aria-label]="'check.title' | t">
        <p class="about">{{ 'check.about' | t }}</p>
        <div class="line">
          <input
            #command
            type="text"
            spellcheck="false"
            [value]="check().command"
            [placeholder]="'check.placeholder' | t"
            [attr.aria-label]="'check.command' | t"
            (keydown.enter)="$event.preventDefault(); save(command.value)"
            (change)="save(command.value)"
          />
          <button
            type="button"
            class="toggle-control"
            role="switch"
            [class.on]="active()"
            [attr.aria-checked]="active()"
            [attr.aria-disabled]="!check().command"
            [attr.aria-label]="'check.enabled' | t"
            (click)="flip()"
          ></button>
        </div>
        @if (others().length) {
          <div class="picks" role="group" [attr.aria-label]="'check.suggestions' | t">
            @for (s of others(); track s) {
              <button type="button" class="pick" (click)="save(s)">{{ s }}</button>
            }
          </div>
        }
      </div>
    }
  `,
  styles: `
    .panel {
      padding: 0 8px 8px 30px;
    }
    .about {
      margin: 0 0 8px;
      font-size: 12px;
      line-height: 1.5;
      color: var(--text-muted);
    }
    .line {
      display: flex;
      align-items: center;
      gap: 10px;
    }
    input {
      flex: 1;
      min-width: 0;
      padding: 6px 8px;
      border: 1px solid var(--border);
      border-radius: 6px;
      background: var(--bg-input);
      color: var(--text-primary);
      font: 12.5px var(--font-code);
    }
    .picks {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
      margin-top: 8px;
    }
    .pick {
      padding: 3px 8px;
      border: 1px solid var(--border);
      border-radius: 6px;
      background: transparent;
      color: var(--text-secondary);
      font: 12px var(--font-code);
      cursor: pointer;
    }
    .pick:hover {
      background: var(--bg-raised);
      color: var(--text-primary);
    }
  `,
})
export class CheckMenuComponent {
  readonly check = input<ProjectCheck>({ command: '', enabled: false, suggestions: [] });
  readonly saved = output<{ command: string; enabled: boolean }>();
  /** The section opened (the parent reads the suggestions again). */
  readonly opened = output<void>();

  readonly open = signal(false);
  readonly active = computed(() => this.check().enabled && !!this.check().command);
  readonly others = computed(() =>
    this.check().suggestions.filter((s) => s !== this.check().command),
  );

  toggle(): void {
    this.open.update((open) => !open);
    if (this.open()) this.opened.emit();
  }

  /** A typed or picked command is meant to run; an empty one switches the check off. */
  save(text: string): void {
    const command = text.trim();
    if (command === this.check().command) return;
    this.saved.emit({ command, enabled: !!command });
  }

  flip(): void {
    const { command, enabled } = this.check();
    if (command) this.saved.emit({ command, enabled: !enabled });
  }
}
