# Sonante website

Public project website: https://tiagoalam.github.io/Sonante/

This branch contains only the static website. The application is maintained on `main`.

## Update the site

- Edit the texts in `source/build.py` (English and Portuguese side by side) and the look in `source/style.css`.
- Run `python3 source/build.py`. It rewrites the pages in the root (English), in `pt/` (Portuguese) and `style.css`. It needs Python 3 and Pillow. Do not edit the generated pages by hand.
- Pictures live in `img/`. They are captures of Sonante 0.9.1 with a demonstration library; artists, albums and covers are fictional. `source/shots.py` shows how they were cropped.
- Fonts are served from `fonts/`, under the SIL Open Font License.
- Preview with `python3 -m http.server 8080` from this directory.

## Addresses that must keep working

- `install.sh`: identical to the approved installer in the application repository.
- `privacy.html`: privacy policy used by the Android app. It uses `assets/icon.svg`.
- `img/app-player.webp`, `img/wall.webp` and `img/ph-player.webp`: shown in the README on `main`.
- The other files in `assets/` belong to the previous site and README.

Treat the application README and release notes as the source of truth for what Sonante does. State limits next to features and do not claim bit-perfect output.
