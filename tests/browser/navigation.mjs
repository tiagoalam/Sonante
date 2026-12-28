// Real clicks: covers in Explore open their album, and "back" from a name on a record returns to that record.
import assert from 'node:assert/strict';
import { albums, scenario } from './fixture.mjs';
import { openBrowser, wait } from './harness.mjs';

const button = text => `[...document.querySelectorAll('button,a')].find(e=>e.offsetParent&&e.textContent.trim()===${JSON.stringify(text)})`;
const back = `[...document.querySelectorAll('button[aria-label="Voltar"]')].find(e=>e.offsetParent)`;
const heading = `([...document.querySelectorAll('main h2')].find(e=>e.offsetParent&&e.closest('main'))?.textContent.trim())`;
const sleeve = `[...document.querySelectorAll('[data-record-sleeve]')].find(e=>e.offsetParent)`;
const inSleeve = name => `[...(${sleeve})?.querySelectorAll('button')??[]].find(e=>e.textContent.trim()===${JSON.stringify(name)})`;
const composer = `[...document.querySelectorAll('[data-album-composers] button')].find(e=>e.offsetParent)`;
const libraryCard = title => `[...document.querySelectorAll('[data-album-open]')].find(e=>e.offsetParent&&e.textContent.includes(${JSON.stringify(title)}))`;
const onRecord = title => `${heading}===${JSON.stringify(title)}&&${sleeve}`;
const CREDITS = ['Selo Exemplo', 'Ana Exemplo', 'Produtora Imaginária', 'Regente Fictício', 'Letrista Inventado', 'Compositora Exemplo'];
const failures = [];
const page = await openBrowser();
const check = async (name, work) => {
  try { await work(); console.log('ok  ', name); }
  catch (error) { failures.push(name); console.log('FAIL', name, '—', error.message.slice(0, 160)); }
};
const nameButton = name => name === 'Compositora Exemplo' ? composer : inSleeve(name);
/** From an open record: each name opens its page, and back returns to the record. */
const roundTrips = async (title, names = CREDITS) => {
  await page.until(onRecord(title));
  for (const name of names) {
    await page.click(nameButton(name));
    await page.until(`${heading}===${JSON.stringify(name)}`);
    await page.click(back);
    await page.until(onRecord(title), 2500);
  }
};

try {
  // Explore: the cover itself, on every shelf.
  await page.load(scenario());
  await page.click(button('Explorar'));
  await page.until(`document.querySelectorAll('.explore-album-shelf .group').length`);
  await wait(800);
  const shelves = await page.evaluate(`[...document.querySelectorAll('.explore-album-shelf')].filter(e=>e.querySelector('.group')).map(e=>e.id)`);
  assert.ok(shelves.some(id => id.includes('forgotten')), `the forgotten shelf is on screen: ${shelves}`);
  const card = id => `document.getElementById(${JSON.stringify(id)}).querySelector('.group')`;
  const cover = id => `${card(id)}.querySelector('.aspect-square')`;
  const detail = `[...document.querySelectorAll('button[aria-label="Voltar"]')].some(e=>e.offsetParent)`;
  for (const id of shelves) {
    await check(`cover opens the album: ${id}`, async () => {
      await page.click(cover(id), 0.2, 0.2);
      await page.until(detail, 2500);
      await page.click(back);
      await page.until(`!(${detail})`);
    });
  }
  await check('Enter on a focused card opens the album', async () => {
    await page.evaluate(`${card(shelves[0])}.querySelector(':scope > button').focus()`);
    await page.key('Enter', 'Enter', 13, '\r');
    await page.until(detail, 2500);
    await page.click(back);
  });
  await check('the play button plays and does not open', async () => {
    await page.load(scenario()); await page.click(button('Explorar'));
    await page.until(cover(shelves[0]));
    await page.click(cover(shelves[0]), 0.5, 0.5);
    assert.equal(await page.evaluate(`!!(${detail})`), false);
    assert.ok(await page.evaluate(`window.__CALLS__.some(([name])=>name==='sqlite_library_local_album_tracks')`), 'the tracks of the album were asked for');
  });
  await check('the queue button opens its menu and not the album', async () => {
    await page.click(`${card(shelves[0])}.querySelector('.album-queue-trigger button')`);
    assert.equal(await page.evaluate(`!!(${detail})`), false);
    assert.ok(await page.evaluate(`!!document.querySelector('[role="menu"]')`));
    await page.key('Escape', 'Escape', 27);
  });

  // Back from a name: from the library, and then the list as before.
  await check('library: record → every name → record → album list', async () => {
    await page.load(scenario()); await page.click(button('Local'));
    await page.click(libraryCard(albums[0].title));
    await roundTrips(albums[0].title);
    await page.click(back);
    await page.until(libraryCard(albums[4].title));
  });
  await check('library: a second record opened from the name page unwinds step by step', async () => {
    await page.load(scenario()); await page.click(button('Local'));
    await page.click(libraryCard(albums[0].title)); await page.until(onRecord(albums[0].title));
    await page.click(inSleeve('Selo Exemplo')); await page.click(libraryCard(albums[1].title));
    await page.until(onRecord(albums[1].title));
    await page.click(inSleeve('Ana Exemplo')); await page.until(`${heading}==='Ana Exemplo'`);
    await page.click(back); await page.until(onRecord(albums[1].title), 2500);
    await page.click(back); await page.until(`${heading}==='Selo Exemplo'`, 2500);
    await page.click(back); await page.until(onRecord(albums[0].title), 2500);
    await page.click(back); await page.until(libraryCard(albums[4].title));
  });
  await check('artist list → artist → back is still the list', async () => {
    await page.load(scenario()); await page.click(button('Local'));
    await page.click(`[...document.querySelectorAll('[role="tab"],button')].find(e=>e.offsetParent&&e.textContent.trim().startsWith('Artistas'))`);
    await page.click(`[...document.querySelectorAll('main button')].find(e=>e.offsetParent&&e.textContent.includes('Artista 1'))`);
    await page.until(`${heading}==='Artista 1'`);
    await page.click(back);
    await page.until(`[...document.querySelectorAll('main button')].some(e=>e.offsetParent&&e.textContent.includes('Artista 4'))`);
  });
  await check('Explore: record → every name → record → Explore', async () => {
    await page.load(scenario()); await page.click(button('Explorar'));
    await page.until(`document.querySelector('[id="explore-forgotten-long-ago-shelf"] .group')`);
    await page.click(`document.querySelector('[id="explore-forgotten-long-ago-shelf"] .group p')`);
    await roundTrips(albums[1].title);
    await page.click(back);
    await page.until(`document.querySelector('[id="explore-forgotten-long-ago-shelf"] .group')?.offsetParent`);
  });
  await check('search: record → every name → record → results', async () => {
    await page.load(scenario()); await page.click(`[...document.querySelectorAll('button')].find(e=>e.offsetParent&&e.textContent.startsWith('Buscar'))`);
    await page.click(`[...document.querySelectorAll('[data-unified-search] input')].find(e=>e.offsetParent)`);
    await page.type(albums[0].title);
    const result = `[...document.querySelectorAll('[data-search-result]')].find(e=>e.offsetParent&&e.getAttribute('aria-label').startsWith('Abrir')&&e.textContent.includes(${JSON.stringify(albums[0].title)}))`;
    await page.click(result);
    await roundTrips(albums[0].title);
    // The bar of the search and the arrow of the view must not both be there, on the record or on a name.
    await page.click(inSleeve('Selo Exemplo'));
    assert.equal(await page.evaluate(`[...document.querySelectorAll('main button, [data-unified-search] button')].filter(e=>e.offsetParent&&(e.getAttribute('aria-label')==='Voltar'||e.textContent.includes('Voltar'))).length`), 1, 'one way back on a name page');
    await page.click(back);
    await page.click(button('Voltar à busca'));
    await page.until(result);
  });
  await check('player: record → every name → record', async () => {
    await page.load(scenario());
    await page.click(button('Álbum de Exemplo'));
    await roundTrips(albums[0].title);
  });
  await check('Appliance, 1024x600: Explore → record → every name → record → Explore', async () => {
    await page.load(scenario('appliance'), 1024, 600); await page.click(button('Explorar'));
    await page.until(`document.querySelector('[id="explore-forgotten-long-ago-shelf"] .group')`);
    await page.click(`document.querySelector('[id="explore-forgotten-long-ago-shelf"] .group .aspect-square')`, 0.2, 0.2);
    await roundTrips(albums[1].title);
    await page.click(back);
    await page.until(`document.querySelector('[id="explore-forgotten-long-ago-shelf"] .group')?.offsetParent`);
  });
} finally { await page.close(); }
console.log(failures.length ? `${failures.length} failed` : 'all passed');
process.exit(failures.length ? 1 : 0);
