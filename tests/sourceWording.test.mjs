import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import i18next from "i18next";

const locale = language => JSON.parse(readFileSync(new URL(`../src/locales/${language}.json`, import.meta.url), "utf8"));

for (const [language, words] of [
  ["pt-BR", { play: "Tocar álbum", back: "Voltar", refresh: "Atualizar biblioteca", zero: "0 álbuns", one: "1 álbum", many: "2 álbuns", search: /^Buscar .*\(Ctrl\+F\)$/ }],
  ["en", { play: "Play album", back: "Back", refresh: "Update library", zero: "0 albums", one: "1 album", many: "2 albums", search: /^Search .*\(Ctrl\+F\)$/ }],
]) test(`Local, Plex and Subsonic say the same thing with the same words (${language})`, async () => {
  const i18n = i18next.createInstance();
  await i18n.init({ lng: language, resources: { [language]: { translation: locale(language) } } });
  const same = (keys, expected, options) => { for (const key of keys) assert.equal(i18n.t(key, options), expected, key); };
  same(["common.playAlbum", "favorites.playAlbum", "localBrowser.playAlbum", "common.playAlbum", "navidrome.playAlbum"], words.play);
  same(["localBrowser.back", "plex.back", "common.backToLibrary", "navidrome.back"], words.back);
  same(["sqliteLibrary.refreshLibrary", "navidrome.refresh"], words.refresh);
  const counts = ["localBrowser.albumsCount", "plex.albumsCount", "navidrome.libraryCount"];
  same(counts, words.zero, { count: 0 });
  same(counts, words.one, { count: 1 });
  same(counts, words.many, { count: 2 });
  for (const key of ["localBrowser.filterPlaceholder", "localBrowser.artistSearchPlaceholder", "plex.searchPlaceholder", "navidrome.search"]) {
    assert.match(i18n.t(key), words.search, key);
  }
});
