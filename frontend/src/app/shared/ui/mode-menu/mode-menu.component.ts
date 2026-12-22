import { Component, computed, ElementRef, input, output, signal, viewChild } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { t } from '../../../core/i18n/i18n';

/** How the chat works: one choice instead of three switches that exclude each other. */
export type ChatMode = 'chat' | 'agent' | 'read-only' | 'autonomous';

const WEB_ICON =
  'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20M2 12h20';
const COMPUTER_ICON =
  'M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 21h8M12 17v4';
const KNOWLEDGE_ICON =
  'M4 19.5A2.5 2.5 0 0 1 6.5 17H20M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z';
const MODE_ICONS: Record<ChatMode, string> = {
  chat: 'M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z',
  agent:
    'M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z',
  'read-only':
    'M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2zM7 11V7a5 5 0 0 1 10 0v4',
  autonomous: 'M13 2 3 14h9l-1 8 10-12h-9l1-8z',
};

/**
 * Everything about how the chat works, behind one quiet button under the composer: mode (chat /
 * agent / read-only / autonomous), internet and computer switches, reasoning level, assistant.
 * The button sums up what is on. The panel stays open, so several things can be set at once.
 */
@Component({
  selector: 'app-mode-menu',
  imports: [TranslatePipe],
  host: { class: 'pop-host', '(keydown.escape)': 'close($event)' },
  templateUrl: './mode-menu.component.html',
})
export class ModeMenuComponent {
  readonly mode = input<ChatMode>('chat');
  readonly web = input(false);
  readonly computer = input(false);
  /** "Mniej narzędzi" of the chat (it matters only with the agent). */
  readonly lean = input(false);
  /** Levels of the current model, "auto" (empty value) first. */
  readonly efforts = input<{ value: string; label: string }[]>([]);
  readonly effort = input('');
  /** Name of the assistant that sets the level itself (then it is not picked here). */
  readonly effortLockedBy = input<string | null>(null);
  /** Knowledge bases and the ones this chat uses. */
  readonly knowledge = input<{ id: string; name: string; line: string }[]>([]);
  readonly knowledgeOn = input<string[]>([]);
  /** The saved MCP servers with their state in this chat (empty = no section). */
  readonly mcp = input<{ id: string; name: string; on: boolean }[]>([]);
  readonly assistants = input<{ id: string; name: string; line: string }[]>([]);
  readonly assistantId = input<string | null>(null);
  /** Saved connection profiles (empty = no section: none saved, or a chat before its first question). */
  readonly profiles = input<{ id: string; name: string; line: string }[]>([]);
  /** The chat's profile; `null` = it follows the active connection. */
  readonly profileId = input<string | null>(null);

  readonly modePicked = output<ChatMode>();
  readonly webToggled = output<void>();
  readonly computerToggled = output<void>();
  readonly leanToggled = output<void>();
  readonly effortPicked = output<string>();
  readonly editEfforts = output<void>();
  /** `null` = no assistant. */
  readonly assistantPicked = output<string | null>();
  readonly manageAssistants = output<void>();
  /** `null` = follow the active connection. */
  readonly profilePicked = output<string | null>();
  readonly knowledgeToggled = output<string>();
  readonly manageKnowledge = output<void>();
  readonly mcpToggled = output<string>();
  readonly manageMcp = output<void>();

  readonly open = signal(false);
  readonly assistantsOpen = signal(false);
  readonly knowledgeOpen = signal(false);
  readonly mcpOpen = signal(false);
  readonly profilesOpen = signal(false);
  readonly icons = MODE_ICONS;
  readonly webIcon = WEB_ICON;
  readonly computerIcon = COMPUTER_ICON;
  readonly knowledgeIcon = KNOWLEDGE_ICON;

  readonly modes = computed((): { id: ChatMode; name: string; line: string }[] => [
    { id: 'chat', name: t('mode.chat'), line: t('mode.chat-line') },
    { id: 'agent', name: t('mode.agent'), line: t('mode.agent-line') },
    { id: 'read-only', name: t('mode.read-only'), line: t('mode.read-only-line') },
    { id: 'autonomous', name: t('mode.autonomous'), line: t('mode.autonomous-line') },
  ]);
  readonly modeName = computed(() => this.modes().find((m) => m.id === this.mode())?.name ?? '');
  readonly computerOn = computed(() => this.computer() && this.mode() !== 'chat');
  readonly leanOn = computed(() => this.lean() && this.mode() !== 'chat');
  readonly effortName = computed(
    () => this.efforts().find((e) => e.value === this.effort())?.label ?? '',
  );
  /** `null` also when the assistant was deleted since. */
  readonly assistantName = computed(
    () => this.assistants().find((a) => a.id === this.assistantId())?.name ?? null,
  );
  readonly assistantChoices = computed(() => [
    { id: null, name: t('chat.assistant-none'), line: t('chat.assistant-none-line') },
    ...this.assistants(),
  ]);
  readonly profileName = computed(
    () => this.profiles().find((p) => p.id === this.profileId())?.name ?? null,
  );
  /** The chat's profile was deleted since: it runs on the active connection until another is picked. */
  readonly profileGone = computed(
    () => this.profiles().length > 0 && !!this.profileId() && !this.profileName(),
  );
  readonly profileChoices = computed(() => [
    { id: null, name: t('mode.profile-active'), line: t('mode.profile-active-line') },
    ...this.profiles(),
  ]);
  /** The MCP section is for the agent only, and not with "Mniej narzędzi" (which starts none). */
  readonly mcpShown = computed(
    () => this.mcp().length > 0 && this.mode() !== 'chat' && !this.lean(),
  );
  readonly mcpOffCount = computed(() => this.mcp().filter((s) => !s.on).length);
  readonly mcpValue = computed(() =>
    t('mode.mcp-count', { on: this.mcp().length - this.mcpOffCount(), total: this.mcp().length }),
  );
  readonly knowledgeNames = computed(() =>
    this.knowledge()
      .filter((k) => this.knowledgeOn().includes(k.id))
      .map((k) => k.name)
      .join(', '),
  );
  /** Everything that is on, in words (the button shows icons for some of it). */
  readonly label = computed(() => {
    const on = [
      this.modeName(),
      this.web() ? t('mode.web') : '',
      this.computerOn() ? t('mode.computer') : '',
      this.leanOn() ? t('mode.lean-short') : '',
      this.mcpShown() && this.mcpOffCount() ? t('mode.mcp-is', { value: this.mcpValue() }) : '',
      this.effort() ? t('mode.effort-is', { level: this.effortName() }) : '',
      this.knowledgeNames() ? t('mode.knowledge-is', { names: this.knowledgeNames() }) : '',
      this.assistantName() ? t('mode.assistant-is', { name: this.assistantName() ?? '' }) : '',
      this.profileGone() ? t('mode.profile-gone-short') : '',
    ];
    return t('mode.summary', { on: on.filter(Boolean).join(', ') });
  });

  private readonly chip = viewChild.required<ElementRef<HTMLButtonElement>>('chip');

  setOpen(open: boolean): void {
    this.open.set(open);
    this.assistantsOpen.set(false);
    this.knowledgeOpen.set(false);
    this.mcpOpen.set(false);
    // A deleted profile asks for another one: its choice is in view at once.
    this.profilesOpen.set(open && this.profileGone());
  }

  pickMode(mode: ChatMode): void {
    if (mode === this.mode()) return;
    // The confirmation of the risky mode comes over the chat: the panel makes room for it.
    if (mode === 'autonomous') this.leave();
    this.modePicked.emit(mode);
  }

  toggleLean(): void {
    if (this.mode() !== 'chat') this.leanToggled.emit(); // a plain chat has no tools to trim
  }

  toggleComputer(): void {
    if (this.mode() !== 'chat') this.computerToggled.emit(); // its tools come with the agent
  }

  pickEffort(level: string): void {
    if (!this.effortLockedBy()) this.effortPicked.emit(level);
  }

  leave(): void {
    this.setOpen(false);
    this.chip().nativeElement.focus();
  }

  /** ↑ ↓ Home End move over everything in the panel (Tab works too). */
  onKey(event: KeyboardEvent): void {
    const panel = event.currentTarget as HTMLElement;
    const items = Array.from(panel.querySelectorAll<HTMLElement>('button'));
    const i = items.indexOf(document.activeElement as HTMLElement);
    const to: Record<string, number> = {
      ArrowDown: (i + 1) % items.length,
      ArrowUp: (i - 1 + items.length) % items.length,
      Home: 0,
      End: items.length - 1,
    };
    const next = to[event.key];
    if (next === undefined) return;
    event.preventDefault();
    items[next].focus();
  }

  /** Esc closes the panel only (not the reply in the chat). */
  close(event: Event): void {
    if (!this.open()) return;
    event.stopPropagation();
    this.leave();
  }
}
