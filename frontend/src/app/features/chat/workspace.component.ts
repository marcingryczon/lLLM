import { Component, computed, ElementRef, inject, Injector, signal } from '@angular/core';
import { NgComponentOutlet } from '@angular/common';
import { AppState, MAX_PANES, PANE_FOCUSED } from '../../core/app-state';
import { Rect, Separator, Zone, zoneAt } from '../../core/pane-layout';
import { ChatComponent } from './chat.component';

/** Share of a split one arrow key press moves its separator. */
const KEY_STEP = 0.05;

const ZONE_LABEL: Record<Zone, string> = {
  left: 'Upuść tutaj — lewa połowa panelu',
  right: 'Upuść tutaj — prawa połowa panelu',
  top: 'Upuść tutaj — górna połowa panelu',
  bottom: 'Upuść tutaj — dolna połowa panelu',
  center: 'Otwórz w tym panelu',
};

/** Space around each pane (half the gap between two panes), px. */
const PANE_GAP = 5;

const pct = (n: number) => `${+(n * 100).toFixed(4)}%`;

/**
 * The chat view: one conversation, or up to `MAX_PANES` in halves and quarters of the window
 * (mockups `Czat v14`, `Czat v17`). Every pane is a `ChatComponent` with its own `AppState`
 * (the root state's chat fields follow the focused pane), placed from `state.paneRects()`;
 * a separator per split is dragged with the mouse or moved with the arrow keys. A session
 * dragged from the sidebar (`state.draggedSession`) is dropped on a pane's edge (split it in
 * half) or its middle (open it there).
 */
@Component({
  selector: 'app-workspace',
  imports: [NgComponentOutlet],
  templateUrl: './workspace.component.html',
  styleUrl: './workspace.component.scss',
})
export class WorkspaceComponent {
  readonly state = inject(AppState);
  readonly chat = ChatComponent;
  readonly split = computed(() => this.state.panes().length > 1);
  /** The pane and zone under a dragged session. */
  readonly dropHint = signal<{ index: number; zone: Zone } | null>(null);
  readonly zoneLabel = ZONE_LABEL;
  private readonly injector = inject(Injector);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injectors = new WeakMap<AppState, Injector>();
  private drag: { sep: Separator; x: number; y: number; id: number } | null = null;

  /** The pane's own state for its `ChatComponent`, and whether it is the focused one. */
  injectorFor(pane: AppState): Injector {
    let injector = this.injectors.get(pane);
    if (!injector) {
      const focused = computed(() => this.state.focusedPane() === pane);
      injector = Injector.create({
        providers: [
          { provide: AppState, useValue: pane },
          { provide: PANE_FOCUSED, useValue: focused },
        ],
        parent: this.injector,
      });
      this.injectors.set(pane, injector);
    }
    return injector;
  }

  title(pane: AppState): string {
    const id = pane.sessionId();
    return this.state.sessionList().find((s) => s.id === id)?.title ?? 'Nowa rozmowa';
  }

  rect(pane: AppState): Rect {
    return this.state.paneRects().get(pane) ?? { x: 0, y: 0, w: 1, h: 1 };
  }

  /** A pane's place as CSS (fractions of the workspace → %). */
  paneStyle(pane: AppState): Record<string, string> {
    const r = this.rect(pane);
    if (!this.split()) return { left: '0', top: '0', width: '100%', height: '100%' };
    const gap = `${PANE_GAP}px`;
    return {
      left: `calc(${pct(r.x)} + ${gap})`,
      top: `calc(${pct(r.y)} + ${gap})`,
      width: `calc(${pct(r.w)} - ${2 * PANE_GAP}px)`,
      height: `calc(${pct(r.h)} - ${2 * PANE_GAP}px)`,
    };
  }

  /** A separator sits on its split's border, across the whole split. */
  sepStyle(s: Separator): Record<string, string> {
    const { x, y, w, h } = s.area;
    return s.dir === 'row'
      ? { left: pct(x + w * s.ratio), top: pct(y), height: pct(h) }
      : { top: pct(y + h * s.ratio), left: pct(x), width: pct(w) };
  }

  /** The separator's value: the first side's share of the split, in %. */
  share(s: Separator): number {
    return Math.round(s.ratio * 100);
  }

  close(index: number): void {
    this.state.closePane(index);
  }

  onSepKey(event: KeyboardEvent, s: Separator): void {
    const keys = s.dir === 'row' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
    const step = event.key === keys[1] ? KEY_STEP : event.key === keys[0] ? -KEY_STEP : 0;
    if (!step) return;
    event.preventDefault();
    this.state.moveSplit(s.path, step);
  }

  startDrag(event: PointerEvent, sep: Separator): void {
    this.drag = { sep, x: event.clientX, y: event.clientY, id: event.pointerId };
    try {
      (event.target as HTMLElement).setPointerCapture(event.pointerId);
    } catch {
      // synthetic events have no active pointer
    }
    event.preventDefault();
  }

  onDrag(event: PointerEvent): void {
    const box = this.host.nativeElement.getBoundingClientRect();
    if (!this.drag || event.pointerId !== this.drag.id) return;
    const { sep } = this.drag;
    const size = sep.dir === 'row' ? box.width * sep.area.w : box.height * sep.area.h;
    if (size <= 0) return;
    const moved = sep.dir === 'row' ? event.clientX - this.drag.x : event.clientY - this.drag.y;
    this.state.moveSplit(sep.path, moved / size);
    this.drag.x = event.clientX;
    this.drag.y = event.clientY;
  }

  endDrag(event: PointerEvent): void {
    if (this.drag?.id === event.pointerId) this.drag = null;
  }

  /** Where a session dropped at this point of pane `index` would go (a full window: only the middle). */
  private zoneFor(event: DragEvent): Zone {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    if (this.state.panes().length >= MAX_PANES || box.width <= 0 || box.height <= 0)
      return 'center';
    return zoneAt((event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height);
  }

  onDragOver(event: DragEvent, index: number): void {
    if (!this.state.draggedSession()) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'copy';
    const zone = this.zoneFor(event);
    const hint = this.dropHint();
    if (hint?.index !== index || hint.zone !== zone) this.dropHint.set({ index, zone });
  }

  onDragLeave(event: DragEvent, index: number): void {
    const to = event.relatedTarget as Node | null;
    if (to && (event.currentTarget as HTMLElement).contains(to)) return;
    if (this.dropHint()?.index === index) this.dropHint.set(null);
  }

  onDrop(event: DragEvent, index: number): void {
    const id = this.state.draggedSession();
    if (!id) return;
    event.preventDefault();
    const zone = this.zoneFor(event);
    this.dropHint.set(null);
    this.state.draggedSession.set(null);
    const session = this.state.sessionList().find((s) => s.id === id);
    if (session) this.state.openAt(session, index, zone);
  }
}
