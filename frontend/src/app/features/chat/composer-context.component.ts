import { Component, inject, input, output } from '@angular/core';
import { AppState, folderName } from '../../core/app-state';
import { ContextMenuService, MENU_ICONS } from '../../core/context-menu';
import { t } from '../../core/i18n/i18n';
import { BranchMenuComponent } from '../../shared/ui/branch-menu/branch-menu.component';
import { ContextMeterComponent } from '../../shared/ui/context-meter/context-meter.component';
import { FoldersMenuComponent } from '../../shared/ui/folders-menu/folders-menu.component';
import { CheckMenuComponent } from '../../shared/ui/check-menu/check-menu.component';
import { KitMenuComponent } from '../../shared/ui/kit-menu/kit-menu.component';
import { ModeMenuComponent } from '../../shared/ui/mode-menu/mode-menu.component';
import { ProcessesMenuComponent } from '../../shared/ui/processes-menu/processes-menu.component';
import type { ModeModel } from './mode.model';
import type { ProcessesModel } from './processes.model';
import type { ProjectModel } from './project.model';

/** Numbers of the context meter. */
export interface ContextMeter {
  percent: number | null;
  short: string;
  exact: string;
  canCompact: boolean;
  compacting: boolean;
}

/**
 * The quiet row under the message box: folders, branch and processes on the left, mode and context
 * on the right. What a menu does lives in the models; a new switch goes into the mode menu.
 */
@Component({
  selector: 'app-composer-context',
  imports: [
    BranchMenuComponent,
    ContextMeterComponent,
    FoldersMenuComponent,
    CheckMenuComponent,
    KitMenuComponent,
    ModeMenuComponent,
    ProcessesMenuComponent,
  ],
  templateUrl: './composer-context.component.html',
  styles: `
    :host {
      display: contents;
    }
  `,
})
export class ComposerContextComponent {
  readonly project = input.required<ProjectModel>();
  readonly modes = input.required<ModeModel>();
  readonly processes = input.required<ProcessesModel>();
  /** `null` = nothing to measure yet. */
  readonly context = input<ContextMeter | null>(null);
  readonly compact = output<void>();

  protected readonly state = inject(AppState);
  protected readonly folderName = folderName;
  private readonly contextMenu = inject(ContextMenuService);

  /** Right click on the folder chip (the project) or on a folder in its panel. */
  onFolderMenu(event: MouseEvent): void {
    const dir = (event.target as Element).closest<HTMLElement>('[data-dir]')?.dataset['dir'];
    if (!dir) return;
    this.contextMenu.openAt(event, [
      {
        label: t('menu.explorer'),
        icon: MENU_ICONS.folder,
        run: () => this.project().openFolder(dir),
      },
      {
        label: t('menu.terminal'),
        icon: MENU_ICONS.terminal,
        run: () => this.project().openTerminal(dir),
      },
      null,
      {
        label: t('menu.copy-name'),
        icon: MENU_ICONS.copy,
        run: () => this.project().copyName(folderName(dir)),
      },
      {
        label: t('menu.copy-path'),
        icon: MENU_ICONS.copy,
        run: () => this.project().copyName(dir),
      },
      null,
      {
        label: t('menu.remove-folder'),
        icon: MENU_ICONS.close,
        run: () => this.project().removeFolder(dir),
      },
    ]);
  }

  /** Right click on the branch chip or on a branch in its panel. */
  onBranchMenu(event: MouseEvent): void {
    const name = (event.target as Element).closest<HTMLElement>('[data-branch]')?.dataset['branch'];
    if (!name) return;
    this.contextMenu.openAt(event, [
      {
        label: t('menu.copy-branch'),
        icon: MENU_ICONS.copy,
        run: () => this.project().copyName(name),
      },
    ]);
  }
}
