// The play button over a cover looks and behaves the same in the Explore page of the four sources.
// With SHOTS=<folder>, saves each card with the pointer on it.
import assert from 'node:assert/strict';
import { fourSources } from './fixture.mjs';
import { openBrowser, wait } from './harness.mjs';

const SOURCES = ['local', 'plex', 'navidrome', 'jellyfin'];
const tab = source => `document.getElementById('explore-source-${source}')`;
const play = `[...document.querySelectorAll('[data-cover-play] button')].find(e=>e.offsetParent)`;
let card, cover;
const measure = () => `(()=>{const b=${play},o=b.parentElement,c=${cover};const B=b.getBoundingClientRect(),C=c.getBoundingClientRect();
  return{dx:Math.round(B.x+B.width/2-(C.x+C.width/2)),dy:Math.round(B.y+B.height/2-(C.y+C.height/2)),size:[Math.round(B.width),Math.round(B.height)],
  color:getComputedStyle(b).backgroundColor,shade:getComputedStyle(o).backgroundColor,shown:getComputedStyle(o).opacity}})()`;
const page = await openBrowser();
const open = async (source, mode, width, height) => {
  card = `(${play})?.closest('.group')`; cover = `(${card})?.querySelector('.aspect-square:not([data-cover-play])')`;
  await page.load(fourSources(mode), width, height);
  await page.click(`[...document.querySelectorAll('button')].find(e=>e.offsetParent&&e.textContent.trim().startsWith('Explorar'))`);
  if (source !== 'local') await page.click(tab(source));
  await page.until(play); await wait(1200);
};
const failures = [];
// Every shelf of every source, the themed ones of Local included, keeps the button on screen for touch.
const shelves = `[...document.querySelectorAll('[data-cover-play]')].filter(o=>o.offsetParent).map(o=>({shelf:o.closest('.explore-album-shelf,section')?.id||'',
  shown:getComputedStyle(o).opacity==='1'}))`;
try {
  for (const [width, height] of [[1024, 600], [800, 480], [1920, 1080]]) for (const source of SOURCES) {
    await open(source, 'appliance', width, height);
    const found = await page.evaluate(shelves);
    const name = `${width}x${height} ${source}`;
    try {
      assert.ok(found.length, 'cards on screen');
      if (source === 'local') assert.ok(found.some(card => /explore-(genre|decade)-shelf/.test(card.shelf)), 'a themed shelf is on screen');
      for (const card of found) assert.ok(card.shown, `${card.shelf} without the button`);
      console.log('ok   every shelf', name, `(${found.length} cards, ${new Set(found.map(card => card.shelf)).size} shelves)`);
    } catch (error) { failures.push(name); console.log('FAIL', name, '—', error.message.slice(0, 200)); }
    if (process.env.SHOTS) {
      await page.evaluate(`document.querySelector('[data-cover-play]').scrollIntoView({block:'start'})`);
      const themed = `document.querySelector('#explore-genre-shelf,#explore-decade-shelf')`;
      if (source === 'local') await page.evaluate(`${themed}.scrollIntoView({block:'start'})`);
      await wait(400);
      await page.screenshot(`${process.env.SHOTS}/explorar-${source}-${width}x${height}.png`);
    }
  }
  for (const [mode, width, height] of [['desktop', 1920, 1080], ['appliance', 1024, 600]]) {
    const found = {};
    for (const source of SOURCES) {
      await open(source, mode, width, height);
      const rest = await page.evaluate(measure());
      await page.evaluate(`(${card}).scrollIntoView({block:'center'})`); await wait(300);
      const box = await page.evaluate(`(()=>{const r=(${card}).getBoundingClientRect();return{x:r.x,y:r.y,width:r.width,height:r.height}})()`);
      await page.hover(cover);
      found[source] = { rest, hover: await page.evaluate(measure()) };
      if (process.env.SHOTS) await page.screenshot(`${process.env.SHOTS}/${mode}-${source}.png`, box);
      // The corner of the cover, away from the button and the queue menu.
      const before = await page.evaluate(`document.body.innerText`);
      await page.click(cover, 0.2, 0.2); await wait(900);
      found[source].opened = await page.evaluate(`!(${play})||!(${play}).closest('.group')||document.body.innerText!==${JSON.stringify(before)}`);
    }
    console.log(mode, JSON.stringify(found));
    for (const source of SOURCES) {
      try {
        const { rest, hover, opened } = found[source];
        assert.ok(opened, 'clicking the cover opens the record');
        const large = mode === 'appliance' && (source === 'local' || source === 'plex');
        assert.deepEqual(rest.size, large ? [56, 56] : [48, 48], 'size');
        assert.equal(rest.color, found.plex.rest.color, 'colour');
        if (mode === 'desktop') {
          assert.ok(Math.abs(hover.dx) <= 1 && Math.abs(hover.dy) <= 1, `centred (${hover.dx}, ${hover.dy})`);
          assert.equal(rest.shown, '0', 'hidden without the pointer');
          assert.equal(hover.shown, '1', 'shown under the pointer');
          assert.equal(hover.shade, found.plex.hover.shade, 'same dimming');
          assert.equal(hover.color, found.plex.hover.color, 'colour under the pointer');
        } else {
          // Touch: on screen without a pointer, where it already was on each card.
          assert.equal(rest.shown, '1', 'always on screen');
          if (source === 'local' || source === 'plex') assert.ok(Math.abs(rest.dx) <= 1 && Math.abs(rest.dy) <= 1, 'centred');
          else assert.ok(rest.dx > 20 && rest.dy > 20, 'in the corner');
        }
        console.log('ok  ', mode, source);
      } catch (error) { failures.push(source); console.log('FAIL', mode, source, '—', error.message.slice(0, 200)); }
    }
  }
} finally { await page.close(); }
console.log(failures.length ? `${failures.length} failed` : 'all passed');
process.exit(failures.length ? 1 : 0);
