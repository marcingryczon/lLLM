import { Component, inject, OnDestroy, OnInit, signal } from '@angular/core';
import { fmt, t } from '../../core/i18n/i18n';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { TauriService } from '../../core/tauri.service';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { folderName } from '../../core/app-state';
import { KnowledgeModel } from './knowledge.model';
import { whenLabel } from '../search/search';

/** Ustawienia → Wiedza: sets of documents the model can look into, chosen per chat in the mode menu. */
@Component({
  selector: 'app-knowledge',
  imports: [TranslatePipe, ConfirmDialogComponent],
  providers: [KnowledgeModel],
  templateUrl: './knowledge.component.html',
  styleUrls: ['../memory/memory.component.scss', './knowledge.component.scss'],
})
export class KnowledgeComponent implements OnInit, OnDestroy {
  readonly knowledge = inject(KnowledgeModel);
  private readonly tauri = inject(TauriService);
  readonly confirmDelete = signal(false);
  readonly fileName = folderName;
  private stop: (() => void) | undefined;
  private gone = false;

  async ngOnInit(): Promise<void> {
    void this.knowledge.load();
    const stop = await this.tauri.onKnowledgeProgress((p) => this.knowledge.onProgress(p));
    if (this.gone) stop();
    else this.stop = stop;
  }

  ngOnDestroy(): void {
    this.gone = true;
    this.stop?.();
  }

  add(folder: boolean): void {
    void this.knowledge.add(folder, t('knowledge.default-name'));
  }

  remove(): void {
    this.confirmDelete.set(false);
    void this.knowledge.remove();
  }

  readonly when = whenLabel;

  /** "12 plików · 340 tys. znaków" */
  size(docs: number, chars: number): string {
    return `${t('knowledge.files', { count: docs })} · ${t('attachment.chars', { count: chars, n: fmt(chars) })}`;
  }
}
