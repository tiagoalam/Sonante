import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import ts from "typescript";
import React from "react";
import * as jsx from "react/jsx-runtime";
import * as icons from "lucide-react";
import i18next from "i18next";
import { renderToStaticMarkup } from "react-dom/server";

const i18n=i18next.createInstance();
await i18n.init({lng:"en",resources:Object.fromEntries(["en","pt-BR"].map(language=>[language,{translation:JSON.parse(readFileSync(new URL(`../locales/${language}.json`,import.meta.url),"utf8"))}]))});
// The public snapshot does not carry windows/ (Windows is still in development); its wording is checked only where the folder exists.
const windowsPath=new URL("../../windows/src/main.tsx",import.meta.url);
const windowsSource=existsSync(windowsPath)?readFileSync(windowsPath,"utf8"):null;
const source=readFileSync(new URL("../components/AudioModeSelector.tsx",import.meta.url),"utf8");
const code=ts.transpileModule(source,{compilerOptions:{jsx:ts.JsxEmit.ReactJSX,module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText;
const exports={};new Function("require","exports",code)(name=>name==="react/jsx-runtime"?jsx:name==="react-i18next"?{useTranslation:()=>({t:i18n.t.bind(i18n)})}:name==="lucide-react"?icons:assert.fail(name),exports);
const nodes=tree=>Array.isArray(tree)?tree.flatMap(nodes):!tree||typeof tree!=="object"?[]:[tree,...nodes(tree.props?.children)];

test("legacy output selector stays two-mode while coordinated settings can expose three distinct experiences",async()=>{
 for(const language of ["en","pt-BR"]){
  await i18n.changeLanguage(language);
  const tree=exports.AudioModeSelector({selected:"equalized",onSelect:assert.fail,pendingSave:true});
  const cards=nodes(tree).filter(node=>node.type==="button"&&node.props["data-audio-mode"]);
  assert.deepEqual(cards.map(card=>card.props["data-audio-mode"]),["direct","shared"]);
  assert.equal(cards.some(card=>card.props["aria-pressed"]),false,"EQ is not inferred as Shared in the legacy selector");
  assert.match(tree.props.className,/grid-cols-1[\s\S]*sm:grid-cols-2/);
  const html=renderToStaticMarkup(tree);
  assert.ok(html.includes(i18n.t("audioExperience.mode.shared")));
  assert.ok(html.includes(i18n.t("audioExperience.mode.directLabel")));

  const coordinated=exports.AudioModeSelector({selected:"equalized",availableModes:["direct","equalized","shared"],onSelect:assert.fail});
  const modeCards=nodes(coordinated).filter(node=>node.type==="button"&&node.props["data-audio-mode"]);
  assert.deepEqual(modeCards.map(card=>card.props["data-audio-mode"]),["direct","equalized","shared"]);
  assert.deepEqual(modeCards.map(card=>card.props["aria-pressed"]),[false,true,false]);
  assert.ok(modeCards.every(card => /h-full/.test(card.props.className) && /w-full/.test(card.props.className)), "mode cards share dimensions independent of selection");
  const coordinatedHtml=renderToStaticMarkup(coordinated);
  for(const key of ["mode.directLabel","mode.equalized","mode.shared","description.direct","description.equalized","description.shared"]){
   assert.ok(coordinatedHtml.includes(i18n.t(`audioExperience.${key}`)),key);
  }
 }
 await i18n.changeLanguage("en");
});

test("Appliance exposes Direct as its main option without misreporting Shared or DSP state",async()=>{
 for(const language of ["en","pt-BR"]){
  await i18n.changeLanguage(language);
  const directOnly=exports.AudioModeSelector({selected:"shared",availableModes:["direct"],presentation:"appliance",onSelect:assert.fail});
  const directCard=nodes(directOnly).find(node=>node.type==="button"&&node.props["data-audio-mode"]==="direct");
  assert.ok(directCard);
  assert.equal(directCard.props["aria-pressed"],false,"Shared or Shared+DSP must not make Direct appear active");
  const directHtml=renderToStaticMarkup(directOnly);
  assert.ok(directHtml.includes(i18n.t("audioExperience.appliance.directLabel")));
  assert.ok(directHtml.includes(i18n.t("audioExperience.appliance.directDescription")));
  assert.doesNotMatch(directHtml,/data-audio-mode="shared"/);

  const sharedAdvanced=exports.AudioModeSelector({selected:"shared",availableModes:["shared"],onSelect:assert.fail});
  const sharedCard=nodes(sharedAdvanced).find(node=>node.type==="button"&&node.props["data-audio-mode"]==="shared");
  assert.equal(sharedCard?.props["aria-pressed"],true,"Shared remains selectable and visibly active in advanced settings");
 }
 await i18n.changeLanguage("en");
});

test("Windows wording stays platform-specific without promising exclusive WASAPI",{skip:windowsSource===null&&"windows/ is not part of this checkout"},()=>{
 assert.match(windowsSource,/alsaDevice:"Windows audio device"/);
 assert.match(windowsSource,/direct:"Direct access to the selected endpoint\. This preview does not confirm exclusivity\."/);
 assert.match(windowsSource,/direct:"Acesso direto ao endpoint selecionado\. Esta prévia não confirma exclusividade\."/);
 assert.doesNotMatch(windowsSource,/mode:\{shared:"WASAPI Shared · Windows",direct:"WASAPI Exclusive/);
});
