// The interface in a headless browser, with a pretend Tauri: no native app, no audio, a throwaway profile.
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const here = fileURLToPath(new URL('.', import.meta.url));
export const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

export async function openBrowser() {
  const vite = await createServer({ configFile: join(here, '../../vite.config.ts'), configLoader: 'runner', root: join(here, '../..'), logLevel: 'error', server: { port: 0, strictPort: false, forwardConsole: false } });
  await vite.listen();
  const url = vite.resolvedUrls.local[0];
  const profile = mkdtempSync(join(tmpdir(), 'sonante-browser-'));
  const chrome = spawn(process.env.CHROME || 'google-chrome-stable', ['--headless=new', '--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4', '--mute-audio', '--no-first-run', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--lang=pt-BR', '--hide-scrollbars', 'about:blank'], { stdio: 'ignore' });
  let port;
  for (let i = 0; i < 200 && !port; i++) { await wait(100); try { port = readFileSync(join(profile, 'DevToolsActivePort'), 'utf8').split('\n')[0]; } catch {} }
  const target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(entry => entry.type === 'page');
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise(resolve => { ws.onopen = resolve; });
  let id = 0; const pending = new Map();
  ws.onmessage = event => { const message = JSON.parse(event.data); const call = pending.get(message.id); if (!call) return; pending.delete(message.id); message.error ? call.reject(new Error(message.error.message)) : call.resolve(message.result); };
  const send = (method, params = {}) => new Promise((resolve, reject) => { pending.set(++id, { resolve, reject }); ws.send(JSON.stringify({ id, method, params })); });
  await send('Runtime.enable'); await send('Page.enable');
  const mock = readFileSync(join(here, 'mock.js'), 'utf8');
  let script;
  const evaluate = async expression => {
    const result = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
    return result.result.value;
  };
  const mouse = (type, x, y, buttons = 0) => send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', buttons, clickCount: 1 });
  const page = {
    evaluate,
    url,
    async load(scenario, width = 1920, height = 1080) {
      if (script) await send('Page.removeScriptToEvaluateOnNewDocument', { identifier: script });
      ({ identifier: script } = await send('Page.addScriptToEvaluateOnNewDocument', { source: `window.__SCENARIO__=${JSON.stringify(scenario)};localStorage.clear();\n${mock}` }));
      await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
      await send('Page.navigate', { url });
      await page.until('document.querySelector("#root")?.children.length && document.body.innerText.length > 40');
      await wait(900);
    },
    async until(expression, timeout = 8000) {
      for (let waited = 0; ; waited += 100) {
        if (await evaluate(`!!(${expression})`).catch(() => false)) return;
        if (waited >= timeout) throw new Error(`timed out waiting for ${expression}`);
        await wait(100);
      }
    },
    /** A real mouse click at a fraction of the box of the element the expression finds: whatever is on top receives it. */
    async click(expression, fx = 0.5, fy = 0.5) {
      await page.until(expression);
      await evaluate(`(${expression}).scrollIntoView({block:'center',inline:'nearest'})`); await wait(250);
      const box = await evaluate(`(()=>{const r=(${expression}).getBoundingClientRect();return{x:r.x,y:r.y,w:r.width,h:r.height}})()`);
      const x = box.x + box.w * fx, y = box.y + box.h * fy;
      await mouse('mouseMoved', x, y); await wait(250);
      await mouse('mousePressed', x, y, 1); await mouse('mouseReleased', x, y); await wait(600);
    },
    async hover(expression) {
      const box = await evaluate(`(()=>{const e=${expression};e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return{x:r.x+r.width/2,y:r.y+r.height/2}})()`);
      await mouse('mouseMoved', box.x, box.y); await wait(600);
    },
    async key(key, code, keyCode, text) {
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode: keyCode, ...(text ? { text } : {}) });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: keyCode }); await wait(600);
    },
    async type(text) { await send('Input.insertText', { text }); await wait(1200); },
    async screenshot(file, clip) {
      const { data } = await send('Page.captureScreenshot', { format: 'png', ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
      writeFileSync(file, Buffer.from(data, 'base64'));
    },
    async close() { chrome.kill(); await vite.close(); await wait(300); rmSync(profile, { recursive: true, force: true }); },
  };
  return page;
}
