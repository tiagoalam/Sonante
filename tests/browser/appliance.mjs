// The Library and the record page on a low screen (800x480). With SHOTS=<folder>, saves each screen.
import assert from 'node:assert/strict';
import { albums, scenario } from './fixture.mjs';
import { openBrowser, wait } from './harness.mjs';

const button = text => `[...document.querySelectorAll('button')].find(e=>e.offsetParent&&e.textContent.trim().startsWith(${JSON.stringify(text)}))`;
const page = await openBrowser();
// How much of the screen's height the element shows, and what stacks above it.
const measure = () => `(()=>{const out={};for(const [name,selector] of Object.entries({main:'main[data-appliance-library],[data-appliance-detail]',
  toolbar:'.appliance-library-toolbar',index:'.appliance-library-index',content:'.appliance-library-content',detail:'[data-appliance-detail-scroll]',
  tracks:'[data-appliance-detail-tracks]',card:'[data-grid-item-index]',art:'[data-appliance-detail-art]'})){
  const e=[...document.querySelectorAll(selector)].find(e=>e.getClientRects().length&&e.offsetParent!==null);
  if(e){const r=e.getBoundingClientRect();out[name]={y:Math.round(r.y),h:Math.round(r.height),seen:Math.round(Math.max(0,Math.min(r.bottom,innerHeight)-Math.max(r.y,0)))};}}
  out.viewport=innerHeight;return out})()`;
try {
  for (const [mode, width, height] of [['appliance', 800, 480], ['appliance', 1024, 600], ['appliance', 1920, 1080], ['desktop', 1920, 1080], ['desktop', 800, 480]]) {
    const value = scenario(mode);
    value.commands.sqlite_library_local_albums = Array.from({ length: 40 }, (_, i) => ({ ...albums[i % albums.length], id: `sqlite:1:${i}`, folder_path: `sqlite-folder://1/${i}`, title: `${albums[i % albums.length].title} ${i}` }));
    await page.load(value, width, height);
    const shot = async name => { if (process.env.SHOTS) await page.screenshot(`${process.env.SHOTS}/${name}-${mode}-${width}x${height}.png`); };
    if (mode === 'appliance') await page.click(button('Biblioteca'));
    await page.until(`document.querySelector('[data-grid-item-index]')`); await wait(800);
    const library = await page.evaluate(measure());
    console.log(mode, `${width}x${height}`, 'library', JSON.stringify(library));
    // At least half of a low screen is left for the records.
    if (mode === 'appliance' && height <= 520) assert.ok(library.content.seen >= height / 2, `library content ${library.content.seen}`);
    await shot('library');
    await page.click(`document.querySelector('[data-grid-item-index] .album-card-caption')`); await wait(1200);
    const record = await page.evaluate(measure());
    console.log(mode, `${width}x${height}`, 'album', JSON.stringify(record));
    if (mode === 'appliance' && height <= 520) assert.ok(record.detail.seen >= height / 2, `record content ${record.detail.seen}`);
    await shot('album');
    if (mode === 'appliance' && height <= 520 && process.env.SHOTS) for (const [name, label] of [['home', 'Início'], ['player', 'Reproduzindo']]) {
      await page.click(button(label)); await wait(900); await shot(name);
    }
  }
} finally { await page.close(); }
