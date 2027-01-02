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

// The personal collections are reached inside the Library, not from a new item of the top menu.
const inside = await openBrowser();
try {
  for (const [width, height] of [[1920, 1080], [800, 480]]) {
    const value = scenario('appliance');
    value.commands.personal_collections_list = [{ id: 1, name: 'Para domingo', created_ms: 1, updated_ms: 1 }];
    value.commands.sqlite_library_artwork_cache_namespace = 'demo';
    value.commands.personal_collection_members = [];
    await inside.load(value, width, height);
    const shot = async name => { if (process.env.SHOTS) await inside.screenshot(`${process.env.SHOTS}/${name}-${width}x${height}.png`); };
    await inside.click(button('Biblioteca'));
    await inside.click(`document.querySelector('.appliance-library-toolbar [data-appliance-collections]')`);
    await inside.until(`document.body.innerText.includes('Para domingo')`);
    const seen = await inside.evaluate(`(()=>{const e=document.querySelector('[data-appliance-collections]'),r=e.getBoundingClientRect();
      return{pressed:e.getAttribute('aria-pressed'),inside:r.right<=innerWidth&&r.left>=0,height:r.height,
      menu:[...document.querySelectorAll('.appliance-navigation button')].map(b=>b.textContent.trim()),
      header:document.querySelector('[data-collections-header]').getBoundingClientRect().height,wide:document.documentElement.scrollWidth<=innerWidth,library:document.querySelector('.appliance-navigation [aria-current=page]')?.textContent.trim()}})()`);
    console.log('collections', `${width}x${height}`, JSON.stringify(seen));
    assert.equal(seen.pressed, 'true');
    assert.ok(seen.inside && seen.wide && seen.height >= 44);
    assert.equal(seen.library, 'Biblioteca');
    assert.ok(!seen.menu.includes('Coleções pessoais'));
    if (height <= 520) assert.ok(seen.header <= 64, `collections header ${seen.header}`);
    await shot('collections');
    // Back to a source from the same row.
    await inside.click(`document.querySelector('#appliance-library-source-local')`);
    await inside.until(`document.querySelector('[data-grid-item-index]')`);
    await shot('collections-back');
  }
} finally { await inside.close(); }

// Search is a named item of the top menu, beside Explore; nothing in the header is cut or wraps.
const menu = await openBrowser();
try {
  for (const [width, height] of [[1920, 1080], [1280, 800], [1200, 800], [1024, 600], [800, 600], [800, 480]]) {
    await menu.load(scenario('appliance'), width, height);
    const seen = await menu.evaluate(`(()=>{const items=[...document.querySelectorAll('.appliance-navigation button')],all=[...document.querySelectorAll('.appliance-header button')];
      return{menu:items.map(b=>b.textContent.trim()),icon:!!items.at(-1).querySelector('svg'),
      actions:[...document.querySelectorAll('.appliance-header-actions button')].map(b=>b.getAttribute('aria-label')),
      rows:new Set(items.map(b=>Math.round(b.getBoundingClientRect().top))).size,
      whole:all.every(b=>{const r=b.getBoundingClientRect();return r.left>=0&&r.right<=innerWidth&&b.scrollWidth<=b.clientWidth+1&&b.getBoundingClientRect().height<70}),
      apart:all.every((a,i)=>all.slice(i+1).every(b=>{const x=a.getBoundingClientRect(),y=b.getBoundingClientRect();return x.right<=y.left+1||y.right<=x.left+1||x.bottom<=y.top+1||y.bottom<=x.top+1}))}})()`);
    console.log('menu', `${width}x${height}`, JSON.stringify(seen));
    assert.deepEqual(seen.menu, ['Início', 'Reproduzindo', 'Biblioteca', 'Explorar', 'Buscar']);
    assert.ok(seen.icon && seen.rows === 1 && seen.whole && seen.apart);
    assert.equal(seen.actions.length, 3);
    await menu.click(button('Buscar'));
    await menu.until(`document.querySelector('[data-unified-search]')`);
    assert.equal(await menu.evaluate(`document.querySelector('.appliance-navigation [aria-current=page]')?.textContent.trim()`), 'Buscar');
    if (process.env.SHOTS) await menu.screenshot(`${process.env.SHOTS}/search-${width}x${height}.png`);
  }
} finally { await menu.close(); }
