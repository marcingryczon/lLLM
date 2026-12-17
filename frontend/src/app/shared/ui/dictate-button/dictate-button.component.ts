import { Component, computed, input, OnDestroy, output, signal } from '@angular/core';
import { t } from '../../../core/i18n/i18n';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { record, Recording } from '../../../core/recorder';

/** A forgotten recording ends by itself. */
export const LONGEST_S = 300;

/**
 * Dictation: the first click records, the second sends the recording to the speech server and the
 * text goes where the cursor is. Esc throws the recording away (and nothing else).
 */
@Component({
  selector: 'app-dictate-button',
  imports: [TranslatePipe],
  template: `
    <button
      type="button"
      class="icon-btn dictate"
      [class.recording]="state() === 'recording'"
      [disabled]="state() === 'working'"
      [attr.aria-pressed]="state() === 'recording'"
      [attr.aria-label]="label()"
      [title]="label()"
      (click)="toggle()"
    >
      <svg
        viewBox="0 0 24 24"
        width="16"
        height="16"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        @if (state() === 'recording') {
          <rect x="7" y="7" width="10" height="10" rx="2" fill="currentColor" />
        } @else {
          <path
            d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3zM19 10v2a7 7 0 0 1-14 0v-2M12 19v3"
          />
        }
      </svg>
    </button>
    @if (state() !== 'idle') {
      <span class="dictate-note" role="status">
        @if (state() === 'recording') {
          <span class="dictate-dot" aria-hidden="true"></span>
          <span class="sr-only">{{ 'dictate.recording' | t }}</span>
          <span aria-hidden="true">{{ time() }}</span>
        } @else {
          {{ 'dictate.working' | t }}
        }
      </span>
    }
  `,
  styleUrl: './dictate-button.component.scss',
})
export class DictateButtonComponent implements OnDestroy {
  /** Turns the recording (WAV, base64) into text. */
  readonly transcribe = input.required<(audio: string) => Promise<string>>();
  readonly start = input<() => Promise<Recording>>(record);
  readonly text = output<string>();
  readonly failed = output<string>();

  readonly state = signal<'idle' | 'recording' | 'working'>('idle');
  readonly seconds = signal(0);
  readonly time = computed(() => {
    const s = this.seconds();
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  });
  readonly label = computed(() =>
    t(this.state() === 'recording' ? 'dictate.stop' : 'dictate.start'),
  );

  private recording: Recording | null = null;
  private timer?: ReturnType<typeof setInterval>;
  private starting = false;
  private gone = false;
  // Captured before the chat sees it: Esc there stops the reply.
  private readonly onKey = (e: KeyboardEvent) => {
    if (e.key !== 'Escape') return;
    e.stopPropagation();
    this.cancel();
  };

  async toggle(): Promise<void> {
    if (this.state() === 'recording') return this.finish();
    if (this.starting) return;
    this.starting = true;
    try {
      const recording = await this.start()();
      if (this.gone) return recording.cancel();
      this.recording = recording;
      this.seconds.set(0);
      this.state.set('recording');
      document.addEventListener('keydown', this.onKey, true);
      this.timer = setInterval(() => {
        this.seconds.update((s) => s + 1);
        if (this.seconds() >= LONGEST_S) void this.finish();
      }, 1000);
    } catch (e) {
      const name = e instanceof DOMException ? e.name : '';
      this.failed.emit(
        name === 'NotAllowedError'
          ? t('dictate.no-access')
          : name === 'NotFoundError'
            ? t('dictate.no-microphone')
            : String(e),
      );
    } finally {
      this.starting = false;
    }
  }

  ngOnDestroy(): void {
    this.gone = true;
    this.cancel();
  }

  private cancel(): void {
    this.take()?.cancel();
    if (this.state() === 'recording') this.state.set('idle');
  }

  private async finish(): Promise<void> {
    const recording = this.take();
    if (!recording) return;
    this.state.set('working');
    try {
      const text = await this.transcribe()(await recording.stop());
      if (this.gone) return;
      if (text) this.text.emit(text);
      else this.failed.emit(t('dictate.nothing'));
    } catch (e) {
      if (!this.gone) this.failed.emit(String(e));
    } finally {
      this.state.set('idle');
    }
  }

  private take(): Recording | null {
    clearInterval(this.timer);
    document.removeEventListener('keydown', this.onKey, true);
    const recording = this.recording;
    this.recording = null;
    return recording;
  }
}
