import { Component, inject, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Router, RouteReuseStrategy, RouterOutlet } from '@angular/router';
import { expect, test } from 'vitest';
import { ChatReuseStrategy } from './chat-reuse.strategy';

let created = 0;

@Component({ selector: 'app-fake-chat', template: '<p>czat {{ live() }}</p>' })
class FakeChat {
  readonly live = signal('');
  constructor() {
    created++;
  }
}

@Component({ selector: 'app-fake-settings', template: '<p>ustawienia</p>' })
class FakeSettings {}

@Component({ selector: 'app-host', imports: [RouterOutlet], template: '<router-outlet />' })
class Host {
  readonly router = inject(Router);
}

test('czat przeżywa przejście do ustawień: ta sama instancja, odpowiedź w toku zostaje', async () => {
  TestBed.configureTestingModule({
    providers: [
      provideRouter([
        { path: 'chat', component: FakeChat },
        { path: 'settings', component: FakeSettings },
      ]),
      { provide: RouteReuseStrategy, useClass: ChatReuseStrategy },
    ],
  });
  const fixture = TestBed.createComponent(Host);
  const router = TestBed.inject(Router);
  await router.navigateByUrl('/chat');
  fixture.detectChanges();
  const chat = fixture.debugElement.query((d) => d.componentInstance instanceof FakeChat)
    .componentInstance as FakeChat;
  chat.live.set('myślę…');

  await router.navigateByUrl('/settings');
  fixture.detectChanges();
  expect(fixture.nativeElement.textContent).toContain('ustawienia');
  await router.navigateByUrl('/chat');
  fixture.detectChanges();

  expect(created).toBe(1);
  expect(fixture.nativeElement.textContent).toContain('czat myślę…');
  expect(fixture.nativeElement.textContent).not.toContain('ustawienia');
});

test('aplikacja używa tej strategii', async () => {
  const { appConfig } = await import('../app.config');
  expect(appConfig.providers).toContainEqual({
    provide: RouteReuseStrategy,
    useClass: ChatReuseStrategy,
  });
});
