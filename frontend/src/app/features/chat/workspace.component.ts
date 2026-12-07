import { Component, computed, ElementRef, inject, Injector } from '@angular/core';
import { NgComponentOutlet } from '@angular/common';
import { AppState, PANE_FOCUSED } from '../../core/app-state';
import { ChatComponent } from './chat.component';

/** Share of the width one arrow key press moves the separator. */
const KEY_STEP = 0.05;

/**
 * The chat view: one conversation, or up to `MAX_PANES` side by side (mockup `Czat v14`).
 * Every pane is a `ChatComponent` with its own `AppState` (the root state's chat fields follow
 * the focused pane); separators between panes are dragged with the mouse or moved with ← →.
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
  private readonly injector = inject(Injector);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injectors = new WeakMap<AppState, Injector>();
  private drag: { index: number; x: number; id: number } | null = null;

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
    return this.state.sessionList().find(s => s.id === id)?.title ?? 'Nowa rozmowa';
  }

  /** The separator's value: the left pane's share of the two panes it divides, in %. */
  share(index: number): number {
    const sizes = this.state.paneSizes();
    return Math.round((sizes[index] / (sizes[index] + sizes[index + 1])) * 100);
  }

  close(index: number): void {
    this.state.closePane(index);
  }

  onSepKey(event: KeyboardEvent, index: number): void {
    const step = event.key === 'ArrowRight' ? KEY_STEP : event.key === 'ArrowLeft' ? -KEY_STEP : 0;
    if (!step) return;
    event.preventDefault();
    this.state.resizePanes(index, step);
  }

  startDrag(event: PointerEvent, index: number): void {
    this.drag = { index, x: event.clientX, id: event.pointerId };
    try {
      (event.target as HTMLElement).setPointerCapture(event.pointerId);
    } catch {
      // synthetic events have no active pointer
    }
    event.preventDefault();
  }

  onDrag(event: PointerEvent): void {
    const width = this.host.nativeElement.getBoundingClientRect().width;
    if (!this.drag || event.pointerId !== this.drag.id || width <= 0) return;
    this.state.resizePanes(this.drag.index, (event.clientX - this.drag.x) / width);
    this.drag.x = event.clientX;
  }

  endDrag(event: PointerEvent): void {
    if (this.drag?.id === event.pointerId) this.drag = null;
  }
}
