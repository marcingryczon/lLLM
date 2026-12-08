import { expect, test } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { AttachmentChipComponent } from './attachment-chip.component';

test('chip pokazuje nazwę, opis i miniaturę; „Usuń” emituje remove', async () => {
  let removed = 0;
  await render(AttachmentChipComponent, {
    inputs: {
      name: 'foto.png',
      detail: 'obraz · 2 KB',
      preview: 'data:image/png;base64,AAAA',
      removable: true,
    },
    on: { remove: () => removed++ },
  });
  expect(screen.getByText('foto.png')).toBeTruthy();
  expect(screen.getByText('obraz · 2 KB')).toBeTruthy();
  expect((screen.getByRole('img') as HTMLImageElement).src).toContain('data:image/png');
  screen.getByRole('button', { name: 'Usuń załącznik foto.png' }).click();
  expect(removed).toBe(1);
});

test('chip z błędem ma rolę alert i bez miniatury pokazuje ikonę pliku', async () => {
  await render(AttachmentChipComponent, {
    inputs: { name: 'stary.doc', detail: 'nieobsługiwany format', error: true },
  });
  expect(screen.getByRole('alert').textContent).toContain('nieobsługiwany format');
  expect(screen.queryByRole('img')).toBeNull();
  expect(screen.queryByRole('button')).toBeNull();
});
