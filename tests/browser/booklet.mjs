// The booklet of a local record: offered only when there are pages, images in the app, PDF outside it.
import assert from 'node:assert/strict';
import { albums, scenario } from './fixture.mjs';
import { openBrowser, wait } from './harness.mjs';

const button = text => `[...document.querySelectorAll('button,a')].find(e=>e.offsetParent&&e.textContent.trim().startsWith(${JSON.stringify(text)}))`;
const record = `[...document.querySelectorAll('[data-album-open]')].find(e=>e.offsetParent&&e.textContent.includes(${JSON.stringify(albums[0].title)}))`;
const pixel = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWpvlQAAAABJRU5ErkJggg==';
const files = [{ name: 'booklet.pdf', kind: 'pdf' }, { name: 'back.jpg', kind: 'image' }, { name: 'Scans/p1.jpg', kind: 'image' }];
const page = await openBrowser();
try {
  for (const [mode, width, height] of [['desktop', 1920, 1080], ['appliance', 800, 480]]) {
    const open = async booklet => {
      const value = scenario(mode);
      Object.assign(value.commands, { sqlite_library_album_booklet: booklet, sqlite_library_booklet_image: pixel, sqlite_library_open_booklet_pdf: null });
      await page.load(value, width, height);
      await page.click(button(mode === 'appliance' ? 'Biblioteca' : 'Local'));
      await page.click(record);
      await page.until(`document.body.innerText.includes('Faixa 2')`);
      await wait(500);
    };
    await open([]);
    assert.equal(await page.evaluate(`!!document.querySelector('[data-booklet-open]')`), false);
    await open(files);
    await page.click(`document.querySelector('[data-booklet-open]')`);
    await page.until(`document.querySelector('[data-booklet] img')`);
    assert.equal(await page.evaluate(`document.querySelectorAll('[data-booklet-pdf]').length`), mode === 'appliance' ? 0 : 1);
    await page.click(`document.querySelector('[data-booklet-next]')`);
    await page.until(`document.querySelector('[data-booklet]').innerText.includes('2 / 2')`);
    if (process.env.SHOTS) await page.screenshot(`${process.env.SHOTS}/booklet-${mode}-${width}x${height}.png`);
    if (mode === 'desktop') {
      await page.click(`document.querySelector('[data-booklet-pdf]')`);
      assert.ok(await page.evaluate(`window.__CALLS__.some(([name,args])=>name==='sqlite_library_open_booklet_pdf'&&args.name==='booklet.pdf')`));
    }
    await page.key('Escape', 'Escape', 27);
    await page.until(`!document.querySelector('[data-booklet]')`);
    console.log('ok  booklet', mode, `${width}x${height}`);
  }
} finally { await page.close(); }
