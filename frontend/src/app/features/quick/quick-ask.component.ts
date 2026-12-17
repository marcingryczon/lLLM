import { Component, ElementRef, inject, OnInit, signal, viewChild } from '@angular/core';
import { TauriService } from '../../core/tauri.service';
import { ThemeService, type Theme } from '../../core/theme.service';
import { ContextMenuService } from '../../core/context-menu';
import { ContextMenuComponent } from '../../shared/ui/context-menu/context-menu.component';
import { TranslatePipe } from '../../core/i18n/translate.pipe';

/**
 * Root of the quick-ask window (global shortcut / tray, mockup `Szybkie pytanie v15`): one field;
 * Enter hands the question to the main window as a new chat, Esc hides the window.
 */
@Component({
  selector: 'app-root',
  imports: [TranslatePipe, ContextMenuComponent],
  templateUrl: './quick-ask.component.html',
  styleUrl: './quick-ask.component.scss',
  host: {
    '(window:focus)': 'focusField()',
    '(document:contextmenu)': 'contextMenu.openAt($event)',
  },
})
export class QuickAskComponent implements OnInit {
  readonly contextMenu = inject(ContextMenuService);
  readonly text = signal('');
  readonly model = signal('');
  private readonly field = viewChild.required<ElementRef<HTMLTextAreaElement>>('field');

  constructor(
    private readonly tauri: TauriService,
    private readonly theme: ThemeService,
  ) {}

  ngOnInit(): void {
    this.theme.init();
    void this.tauri
      .getSettings()
      .then((s) => {
        this.model.set(s.model ?? '');
        if (s.theme === 'dark' || s.theme === 'light' || s.theme === 'system')
          this.theme.set(s.theme as Theme);
      })
      .catch(() => {
        // brak backendu
      });
    setTimeout(() => this.focusField());
  }

  /** Every time the window comes back the field is ready for typing. */
  focusField(): void {
    const el = this.field().nativeElement;
    el.focus();
    el.select();
  }

  onKey(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      e.preventDefault();
      void this.tauri.hideQuickAsk().catch(() => {});
    } else if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      this.send();
    }
  }

  send(): void {
    const text = this.text().trim();
    if (!text) return;
    void this.tauri.quickAsk(text).catch(() => {});
    this.text.set('');
    // The binding may not have seen the typed text yet, so it would not clear the field itself.
    this.field().nativeElement.value = '';
  }
}
