import {
  Component,
  computed,
  DestroyRef,
  effect,
  ElementRef,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { folderName } from '../../../core/app-state';
import type { GitBranches } from '../../../core/types';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { t } from '../../../core/i18n/i18n';
import { CHECK_ICON, COPIED_FOR, COPY_ICON } from '../folders-menu/folders-menu.component';

/** From this many branches the panel has a filter field. */
const FILTER_FROM = 8;

/**
 * Git branch of the project folder: a composer chip next to the folder (only in a repository) and a
 * panel with the other branches — click switches, the icon copies the name. The parent runs git
 * and passes its refusal as `error`; styles: `.pop-*` in `_popmenu.scss`.
 */
@Component({
  selector: 'app-branch-menu',
  imports: [TranslatePipe],
  host: { class: 'pop-host', '(keydown.escape)': 'close($event)' },
  templateUrl: './branch-menu.component.html',
})
export class BranchMenuComponent {
  /** `null` = the folder is not a git repository (no chip). */
  readonly branches = input<GitBranches | null>(null);
  /** The agent works in the folder: its files must not change under it. */
  readonly locked = input(false);
  readonly error = input<string | null>(null);
  /** What a merge did. */
  readonly notice = input<string | null>(null);
  /** Branch name offered for a separate copy of the project. */
  readonly suggestedCopy = input('');
  readonly switched = output<string>();
  readonly copyName = output<string>();
  /** Make a separate copy of the project on this new branch. */
  readonly createCopy = output<string>();
  readonly merge = output<void>();
  readonly removeCopy = output<void>();
  /** The panel opened (the parent reads the branches again). */
  readonly opened = output<void>();

  readonly open = signal(false);
  readonly query = signal('');
  readonly naming = signal(false);
  readonly folderName = folderName;
  readonly copied = signal<string | null>(null);
  readonly many = computed(() => {
    const b = this.branches();
    return !!b && b.local.length + b.remote.length >= FILTER_FROM;
  });
  readonly check = CHECK_ICON;
  readonly copyIcon = COPY_ICON;
  readonly label = computed(() => {
    const b = this.branches();
    const name = b?.current ?? '';
    return b?.detached ? t('branch.detached', { name }) : t('branch.chip-label', { name });
  });
  readonly groups = computed(() => {
    const b = this.branches();
    const q = this.query().trim().toLowerCase();
    const matching = (names: string[]) => names.filter((n) => n.toLowerCase().includes(q));
    return [
      { label: t('branch.local'), remote: false, names: matching(b?.local ?? []) },
      { label: t('branch.remote'), remote: true, names: matching(b?.remote ?? []) },
    ].filter((g) => g.names.length);
  });

  private readonly chip = viewChild<ElementRef<HTMLButtonElement>>('chip');
  private timer?: ReturnType<typeof setTimeout>;
  /** The branch asked for: once the folder is on it, the panel closes. */
  private wanted: string | null = null;

  constructor() {
    inject(DestroyRef).onDestroy(() => clearTimeout(this.timer));
    effect(() => {
      const current = this.branches()?.current;
      if (this.wanted && current === this.wanted) untracked(() => this.hide());
    });
  }

  isCurrent(name: string): boolean {
    const b = this.branches();
    return !!b && !b.detached && b.current === name;
  }

  copyLabel(name: string): string {
    return this.copied() === name ? t('chat.copied') : t('branch.copy', { name });
  }

  startNaming(): void {
    this.naming.update((on) => !on);
  }

  create(branch: string): void {
    const name = branch.trim();
    if (!name || this.locked()) return;
    this.wanted = name; // the panel closes once the chat works on it
    this.createCopy.emit(name);
  }

  onFilter(event: Event): void {
    if (event.target instanceof HTMLInputElement) this.query.set(event.target.value);
  }

  pick(name: string): void {
    if (this.locked() || this.isCurrent(name)) return;
    this.wanted = name;
    this.switched.emit(name);
  }

  copy(name: string): void {
    this.copyName.emit(name);
    this.copied.set(name);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.copied.set(null), COPIED_FOR);
  }

  setOpen(open: boolean): void {
    this.open.set(open);
    this.wanted = null;
    this.query.set('');
    this.naming.set(false);
    if (open) this.opened.emit();
  }

  private hide(): void {
    this.setOpen(false);
    this.chip()?.nativeElement.focus();
  }

  /** Esc closes the panel only (not the reply in the chat). */
  close(event: Event): void {
    if (!this.open()) return;
    event.stopPropagation();
    this.hide();
  }
}
