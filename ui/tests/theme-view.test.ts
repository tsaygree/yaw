// What a theme column shows (DESIGN.md §9.2): the time range, the switch button, the caption under the preview,
// the preview model, the slideshow badge, the picture count, the Fit choices and the Empty space colors. The
// module is pure (no Solid, no DOM); it is imported inside each test. Inputs are synthetic.
import { describe, expect, test } from 'vitest';
import type { Background } from '../src/contract/generated/Background';
import type { Current } from '../src/contract/generated/Current';
import type { Mode } from '../src/contract/generated/Mode';
import type { PictureCount } from '../src/contract/generated/PictureCount';
import type { Source } from '../src/contract/generated/Source';
import type { Status } from '../src/contract/generated/Status';
import type { Theme } from '../src/contract/generated/Theme';
import type { ThemeView } from '../src/contract/generated/ThemeView';
import type { Thumbnails } from '../src/contract/generated/Thumbnails';

const DAY = 'C:/Users/you/Pictures/Day';
const A_JPG = `${DAY}/a.jpg`;
const IMAGE = 'data:image/png;base64,AAAA';

// A synthetic saved background; the display-only path, folder and colors are chosen per test.
const background = (
  source: Source,
  mode: Mode,
  saved: { path?: string | null; folder?: string | null; colors?: string[] } = {},
): Background => ({
  source,
  mode,
  picture: { path: saved.path ?? null, fit: 'center', fill: '#102030' },
  pictureSlideshow: {
    folder: saved.folder ?? null,
    includeSubfolders: false,
    intervalMinutes: 15,
    shuffle: true,
    fit: 'tile',
    fill: '#405060',
  },
  color: { value: '#A1B2C3' },
  colorSlideshow: { colors: saved.colors ?? [], intervalMinutes: 30, shuffle: true },
});

const view = (current: Current, pictures: PictureCount | null = null): ThemeView => ({ current, pictures });

const status = (theme: Theme, manual: boolean, paused: boolean): Status => ({
  theme,
  manual,
  paused,
  text: 'synthetic',
  tray: 'synthetic',
});

const payload = (paths: { path: string; image: string | null }[]): Thumbnails => ({
  theme: 'light',
  folder: DAY,
  includeSubfolders: false,
  pictures: paths.map(({ path, image }) => ({ path, hdr: false, image })),
});

describe('theme view', () => {
  test('range text runs from each start to a minute before the other start', async () => {
    const { rangeText } = await import('../src/theme/view');
    const cases: [string, string, string, string][] = [
      ['08:00', '17:00', '08:00 \u2013 16:59', '17:00 \u2013 07:59'],
      ['06:30', '00:00', '06:30 \u2013 23:59', '00:00 \u2013 06:29'],
      ['00:01', '23:59', '00:01 \u2013 23:58', '23:59 \u2013 00:00'],
    ];
    for (const [lightStart, darkStart, light, dark] of cases) {
      const schedule = { lightStart, darkStart };
      expect(rangeText(schedule, 'light'), `${lightStart} light`).toBe(light);
      expect(rangeText(schedule, 'dark'), `${lightStart} dark`).toBe(dark);
    }
    expect(rangeText({ lightStart: '08:00', darkStart: '17:00' }, 'light')?.slice(5, 8)).toBe(' \u2013 ');
    const broken = { lightStart: 'x', darkStart: '17:00' };
    expect(rangeText(broken, 'light')).toBeNull();
    expect(rangeText(broken, 'dark')).toBeNull();
  });

  test('switch action depends on the shown theme and the manual switch only', async () => {
    const { switchAction, switchLabel } = await import('../src/theme/view');
    const themes: Theme[] = ['light', 'dark'];
    let combinations = 0;
    for (const shown of themes) {
      for (const column of themes) {
        for (const manual of [false, true]) {
          for (const paused of [false, true]) {
            const expected = column !== shown ? 'switch' : manual ? 'back' : 'on';
            expect(
              switchAction(status(shown, manual, paused), column),
              `${shown} ${column} ${manual} ${paused}`,
            ).toBe(expected);
            combinations++;
          }
        }
      }
    }
    expect(combinations).toBe(16);
    expect(switchLabel('switch', 'light')).toBe('Switch to Light now');
    expect(switchLabel('switch', 'dark')).toBe('Switch to Dark now');
    expect(switchLabel('back', 'light')).toBe('Back to schedule');
    expect(switchLabel('back', 'dark')).toBe('Back to schedule');
    expect(switchLabel('on', 'light')).toBe('On the desktop now');
    expect(switchLabel('on', 'dark')).toBe('On the desktop now');
  });

  test('caption names what the engine shows', async () => {
    const { caption, pictureName } = await import('../src/theme/view');
    const saved = background('picture', 'slideshow', { folder: DAY });
    const picture = (path: string): Current => ({ kind: 'picture', path, fit: 'fill', fill: '#000000' });
    expect(caption(saved, view({ kind: 'own' }))).toStrictEqual({ kind: 'own' });
    expect(caption(saved, view(picture(A_JPG)))).toStrictEqual({
      kind: 'picture',
      name: 'a.jpg',
      hdr: false,
    });
    expect(caption(saved, view(picture('C:\\Users\\you\\Pictures\\Day\\c.JXR')))).toStrictEqual({
      kind: 'picture',
      name: 'c.JXR',
      hdr: true,
    });
    expect(caption(saved, view(picture('C:/Users/you/x.jxr.jpg')))).toStrictEqual({
      kind: 'picture',
      name: 'x.jxr.jpg',
      hdr: false,
    });
    expect(caption(saved, view({ kind: 'color', value: '#1E3A8A' }))).toStrictEqual({
      kind: 'color',
      value: '#1E3A8A',
    });
    expect(pictureName('sun.jpg')).toBe('sun.jpg');
  });

  test('caption explains an empty preview from the saved settings', async () => {
    const { caption } = await import('../src/theme/view');
    const nothing: Current = { kind: 'nothing' };
    const cases: [Background, PictureCount | null, string][] = [
      [background('picture', 'single', { path: null }), null, 'No picture chosen'],
      [background('picture', 'slideshow', { folder: null }), null, 'No folder chosen'],
      [
        background('picture', 'slideshow', { folder: DAY }),
        { pictures: 0, hdr: 0 },
        'The folder has no pictures',
      ],
      [background('picture', 'slideshow', { folder: DAY }), null, 'Nothing to show yet'],
      [background('color', 'slideshow', { colors: [] }), null, 'No colors yet'],
      [background('color', 'slideshow', { colors: ['#0A0B0C', '#123456'] }), null, 'Nothing to show yet'],
      [background('picture', 'single', { path: A_JPG }), null, 'Nothing to show yet'],
    ];
    for (const [saved, pictures, why] of cases) {
      expect(caption(saved, view(nothing, pictures)), why).toStrictEqual({ kind: 'nothing', why });
    }
  });

  test('preview uses a thumbnail only for the exact current path', async () => {
    const { previewOf } = await import('../src/theme/view');
    const current = view({ kind: 'picture', path: A_JPG, fit: 'fit', fill: '#102030' });
    const picture = (image: string | null) => ({ kind: 'picture', fit: 'fit', fill: '#102030', image });
    expect(previewOf(current, payload([{ path: A_JPG, image: IMAGE }]))).toStrictEqual(picture(IMAGE));
    expect(previewOf(current, payload([{ path: A_JPG, image: null }]))).toStrictEqual(picture(null));
    expect(previewOf(current, payload([{ path: `${DAY}/b.jpg`, image: IMAGE }]))).toStrictEqual(
      picture(null),
    );
    expect(previewOf(current, payload([{ path: `${DAY}/A.jpg`, image: IMAGE }]))).toStrictEqual(
      picture(null),
    );
    expect(previewOf(current, null)).toStrictEqual(picture(null));
    const thumbnails = payload([{ path: A_JPG, image: IMAGE }]);
    expect(previewOf(view({ kind: 'own' }), thumbnails)).toStrictEqual({ kind: 'own' });
    expect(previewOf(view({ kind: 'color', value: '#1E3A8A' }), thumbnails)).toStrictEqual({
      kind: 'color',
      value: '#1E3A8A',
    });
    expect(previewOf(view({ kind: 'nothing' }), thumbnails)).toStrictEqual({ kind: 'nothing' });
  });

  test('slideshow badge marks a saved slideshow', async () => {
    const { slideshowBadge } = await import('../src/theme/view');
    expect(slideshowBadge(background('picture', 'slideshow'))).toBe(true);
    expect(slideshowBadge(background('color', 'slideshow'))).toBe(true);
    expect(slideshowBadge(background('picture', 'single'))).toBe(false);
    expect(slideshowBadge(background('color', 'single'))).toBe(false);
    expect(slideshowBadge(background('none', 'slideshow'))).toBe(false);
  });

  test('count text names the pictures and the HDR ones', async () => {
    const { countText } = await import('../src/theme/view');
    expect(countText(null)).toBeNull();
    expect(countText({ pictures: 1, hdr: 0 })).toBe('1 picture');
    expect(countText({ pictures: 0, hdr: 0 })).toBe('0 pictures');
    expect(countText({ pictures: 3, hdr: 1 })).toBe('3 pictures, 1 HDR');
    expect(countText({ pictures: 1, hdr: 1 })).toBe('1 picture, 1 HDR');
    expect(countText({ pictures: 2, hdr: 2 })).toBe('2 pictures, 2 HDR');
  });

  test('fit choices and empty space follow the mockup', async () => {
    const { FIT_CHOICES, showsEmptySpace } = await import('../src/theme/view');
    expect(FIT_CHOICES).toStrictEqual([
      { value: 'fill', label: 'Fill' },
      { value: 'fit', label: 'Fit' },
      { value: 'stretch', label: 'Stretch' },
      { value: 'tile', label: 'Tile' },
      { value: 'center', label: 'Center' },
      { value: 'span', label: 'Span' },
    ]);
    for (const choice of FIT_CHOICES) expect(Object.keys(choice)).not.toContain('disabled');
    expect(showsEmptySpace('fit')).toBe(true);
    expect(showsEmptySpace('center')).toBe(true);
    for (const fit of ['fill', 'stretch', 'tile', 'span'] as const)
      expect(showsEmptySpace(fit), fit).toBe(false);
  });

  test('quick fills keep the mockup order and add another fill once', async () => {
    const { QUICK_FILLS, fillChoices } = await import('../src/theme/view');
    const quick = ['#000000', '#1F1F1F', '#4C4A48', '#7A7574', '#F3F3F3', '#FFFFFF'];
    expect(QUICK_FILLS).toStrictEqual(quick);
    for (const fill of ['#1F1F1F', '#1f1f1f']) {
      const choices = fillChoices(fill);
      expect(choices, fill).toStrictEqual(quick);
      expect(choices, fill).not.toBe(QUICK_FILLS);
    }
    const extra = fillChoices('#D6ECFF');
    expect(extra).toStrictEqual([...quick, '#D6ECFF']);
    extra.push('#123456');
    fillChoices('#000000').push('#654321');
    expect(QUICK_FILLS).toStrictEqual(quick);
  });
});
