// The Local library by folders, on the computer and in the Appliance. With SHOTS=<folder>, saves each screen.
import assert from 'node:assert/strict';
import { albums, scenario } from './fixture.mjs';
import { openBrowser, wait } from './harness.mjs';

const button = text => `[...document.querySelectorAll('button,a,[role=tab]')].find(e=>e.offsetParent&&e.textContent.trim().startsWith(${JSON.stringify(text)}))`;
const folder = name => `[...document.querySelectorAll('[data-folder]')].find(e=>e.offsetParent&&e.dataset.folder===${JSON.stringify(name)})`;
const record = title => `[...document.querySelectorAll('[data-album-open]')].find(e=>e.offsetParent&&e.textContent.includes(${JSON.stringify(title)}))`;
const page = await openBrowser();
try {
  for (const [mode, width, height] of [['desktop', 1920, 1080], ['appliance', 1920, 1080], ['appliance', 800, 480]]) {
    const value = scenario(mode);
    value.commands.sqlite_library_local_albums = albums.map((album, i) => ({ ...album,
      folder_segments: i < 2 ? ['Coletâneas', album.title] : i < 3 ? ['Samba', 'Antigos', album.title] : [album.title] }));
    value.commands.sqlite_library_missing_folders = [1];
    value.commands.sqlite_library_sources = [{ id: 1, path: '/demo/Music', displayName: 'Música', generation: 1, trackCount: 20 }];
    await page.load(value, width, height);
    const shot = async name => { if (process.env.SHOTS) await page.screenshot(`${process.env.SHOTS}/${name}-${mode}-${width}x${height}.png`); };
    await page.click(button(mode === 'appliance' ? 'Biblioteca' : 'Local'));
    await page.click(button('Pastas'));
    await page.until(folder('Coletâneas'));
    await page.until(`document.querySelector('[data-local-folders] [role=alert]')?.textContent.includes('Música: Pasta não encontrada')`);
    await shot('folders');
    await page.click(folder('Coletâneas'));
    await page.until(record(albums[0].title));
    await shot('folder-open');
    // The card in a folder queues and plays as anywhere else.
    const card = `(${record(albums[0].title)}).closest('[data-grid-item-index]')`;
    await page.click(`${card}.querySelector('.album-queue-trigger button')`);
    assert.ok(await page.evaluate(`!!document.querySelector('[role="menu"]')`));
    await page.key('Escape', 'Escape', 27);
    await page.click(record(albums[0].title));
    await page.until(`document.body.innerText.includes('Faixa 2')`);
    await page.click(`[...document.querySelectorAll('button[aria-label="Voltar"]')].find(e=>e.offsetParent)`);
    // Back where one was, then up, then two levels down.
    await page.until(record(albums[1].title));
    await page.click(`document.querySelector('[data-folder-up]')`);
    await page.click(folder('Samba'));
    await page.click(folder('Antigos') + '??' + record(albums[2].title));
    assert.ok(await page.evaluate(`!(document.documentElement.scrollWidth>innerWidth)`));
    console.log('ok  folders', mode, `${width}x${height}`);
    await wait(300);
  }
} finally { await page.close(); }
