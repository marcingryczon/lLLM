import { computed, effect, signal, untracked } from '@angular/core';
import { AppState, folderFields } from '../../core/app-state';
import { copyText } from '../../core/clipboard';
import { t } from '../../core/i18n/i18n';
import type { TauriService } from '../../core/tauri.service';
import type { GitBranches, KitItem, ProjectCheck } from '../../core/types';

/** "Nowy ekran logowania" → "nowy-ekran-logowania". */
export function branchName(title: string): string {
  return title
    .toLowerCase()
    .replace(/ł/g, 'l')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .slice(0, 40)
    .replace(/^-+|-+$/g, '');
}

const NO_CHECK: ProjectCheck = { command: '', enabled: false, suggestions: [] };

/**
 * The folders of the chat on screen, the git branch of the project and its `.agents` files —
 * what the left side of the row under the message box shows. Create it in an injection context.
 */
export class ProjectModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
    /** A reply runs in the chat on screen: the branch must not change under the agent. */
    private readonly busy: () => boolean,
    private readonly fail: (message: string) => void,
  ) {
    effect(() => {
      this.state.project();
      untracked(() => {
        this.kit.set([]);
        void this.refreshKit();
        this.check.set(NO_CHECK);
        void this.refreshCheck();
        this.branches.set(null);
        this.branchError.set(null);
        this.branchNotice.set(null);
      });
    });
    // The agent may have switched the branch: read it when the project opens and after each reply.
    effect(() => {
      this.state.project();
      if (!this.busy()) untracked(() => void this.refreshBranches());
    });
  }

  /** "Dodaj folder…": the first folder is the project, the next ones join it. */
  async addFolder(): Promise<void> {
    await this.orFail(async () => {
      const dir = await this.tauri.pickFolder();
      const dirs = this.state.folders();
      if (dir && !dirs.includes(dir)) await this.applyFolders([...dirs, dir]);
    });
  }

  async removeFolder(dir: string): Promise<void> {
    await this.orFail(() => this.applyFolders(this.state.folders().filter((d) => d !== dir)));
  }

  async openFolder(dir: string): Promise<void> {
    await this.orFail(() => this.tauri.openFolder(dir));
  }

  async openTerminal(dir: string): Promise<void> {
    await this.orFail(() => this.tauri.openTerminal(dir));
  }

  /** Folder or branch name from the menus. */
  copyName(name: string): void {
    void copyText(name);
  }

  private async orFail(work: () => Promise<void>): Promise<void> {
    try {
      await work();
    } catch (e) {
      this.fail(String(e));
    }
  }

  private async applyFolders(dirs: string[]): Promise<void> {
    const sessionId = this.state.sessionId();
    if (sessionId) {
      await this.tauri.setSessionFolders(sessionId, dirs);
      this.state.patchSession(sessionId, folderFields(dirs));
    }
    this.state.setFolders(dirs);
  }

  /** Git branch of the project folder (`null` = no repository) and git's refusal to switch it. */
  readonly branches = signal<GitBranches | null>(null);
  readonly branchError = signal<string | null>(null);
  readonly branchNotice = signal<string | null>(null);
  private readonly switchingBranch = signal(false);
  readonly branchLocked = computed(() => this.busy() || this.switchingBranch());

  /** Read again whenever it may have changed outside the app or by the agent. */
  async refreshBranches(): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    const found = await this.tauri.gitBranches(dir).catch(() => null);
    if (dir === this.state.project() && !this.switchingBranch()) this.branches.set(found);
  }

  onBranchesOpen(): void {
    this.branchError.set(null);
    this.branchNotice.set(null);
    void this.refreshBranches();
  }

  async switchBranch(branch: string): Promise<void> {
    const dir = this.state.project();
    if (!dir || this.branchLocked()) return;
    this.branchError.set(null);
    this.switchingBranch.set(true);
    try {
      const now = await this.tauri.switchGitBranch(dir, branch);
      if (dir === this.state.project()) {
        this.branches.set(now);
        void this.refreshKit(); // the other branch may have other .agents files
      }
    } catch (e) {
      if (dir === this.state.project()) this.branchError.set(String(e));
    } finally {
      this.switchingBranch.set(false);
    }
  }

  /** A branch name for a copy of the project, from the chat's title. */
  readonly suggestedCopy = computed(() => {
    const title = this.state.sessionList().find((s) => s.id === this.state.sessionId())?.title;
    return branchName(title ?? '') || t('copy.default-branch');
  });

  /** The chat moves to its own copy of the project; other chats stay where they are. */
  async createCopy(branch: string): Promise<void> {
    await this.onCopy(async (dir) => {
      const copy = await this.tauri.createProjectCopy(dir, branch);
      await this.applyFolders([copy, ...this.state.extraDirs()]);
    });
  }

  async mergeCopy(): Promise<void> {
    await this.onCopy(async (dir) => {
      const into = await this.tauri.mergeProjectCopy(dir);
      this.branchNotice.set(t('copy.merged', { branch: into }));
    });
  }

  async removeCopy(): Promise<void> {
    await this.onCopy(async (dir) => {
      const main = await this.tauri.removeProjectCopy(dir);
      await this.applyFolders([main, ...this.state.extraDirs()]);
      this.state.sessionsReload.update((n) => n + 1); // other chats of the copy moved too
    });
  }

  private async onCopy(work: (dir: string) => Promise<void>): Promise<void> {
    const dir = this.state.project();
    if (!dir || this.branchLocked()) return;
    this.branchError.set(null);
    this.branchNotice.set(null);
    this.switchingBranch.set(true);
    try {
      await work(dir);
    } catch (e) {
      this.branchError.set(String(e));
    } finally {
      this.switchingBranch.set(false);
    }
    await this.refreshBranches();
  }

  /** The command the app runs after the agent's edits in this project. */
  readonly check = signal<ProjectCheck>(NO_CHECK);

  async refreshCheck(): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    const check = await this.tauri.projectCheck(dir).catch(() => null);
    if (check && dir === this.state.project()) this.check.set(check);
  }

  async saveCheck(next: { command: string; enabled: boolean }): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    await this.orFail(async () => {
      await this.tauri.setProjectCheck(dir, next.command, next.enabled);
      if (dir === this.state.project()) this.check.update((c) => ({ ...c, ...next }));
    });
  }

  /** Files of the project's `.agents` folder (rules, skills, commands, roles) with their switches. */
  readonly kit = signal<KitItem[]>([]);

  /** Read again when shown: the files are edited outside the app. */
  async refreshKit(): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    const list = await this.tauri.projectKit(dir).catch(() => null);
    if (list && dir === this.state.project()) this.kit.set(list);
  }

  async toggleKit(item: KitItem): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    try {
      const list = await this.tauri.setProjectKit(dir, item.path, !item.enabled);
      if (dir === this.state.project()) this.kit.set(list);
    } catch (e) {
      this.fail(String(e));
    }
  }

  async openKitFolder(): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    try {
      await this.tauri.openProjectKit(dir);
    } catch (e) {
      this.fail(String(e));
    }
  }
}
