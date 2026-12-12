# Sonante website

Public project website: https://tiagoalam.github.io/Sonante/

This branch contains only the static website. The application is maintained on `main`.

## Update the site

- Edit `content.js` for feature groups and gallery captions. The manual package cards are automatic: `site.js` queries the latest stable GitHub release and excludes drafts and prereleases. Keep the root `install.sh` identical to the approved installer from the application repository; the public URL is `https://tiagoalam.github.io/Sonante/install.sh`.
- Edit `index.html` for the introduction, about text, audio explanation and installation requirements.
- Edit `style.css` for visual changes; `site.js` renders content and handles the gallery and screenshot dialog.
- Place screenshots in `assets/`. Images on this site are edited demonstrations using fictional music metadata and abstract artwork, not unmodified application captures. Keep that disclosure visible.
- Treat the application README and release notes as the source of truth for functionality. Preserve explicit activation for network services and avoid claims of measured or verified bit-perfect output.

No build step or dependencies are required. Preview with `python3 -m http.server 8080` from this directory. GitHub Pages publishes the root of the `gh-pages` branch. Relative asset paths support the `/Sonante/` base path.

## Review before publishing

Check automatic downloads against the latest stable release assets, screenshots and their captions, all navigation links, keyboard access to the gallery/dialog and features, and narrow-screen layout. Commit and push to `gh-pages`; check the GitHub Pages deployment before claiming publication is complete.

Prepared locally from the public `gh-pages` branch. This draft adds the universal installer recommendation while retaining manual release downloads, existing visual assets and live latest-stable package lookup. The JavaScript excludes drafts and prereleases, so operational prereleases are never recommended. No site files have been published. © 2026 Tiago Alam. The project code is GPL-3.0-only; see the application repository for full license and third-party notices.

The latest-release link remains available if JavaScript is disabled, the GitHub API is unavailable or rate-limited, or the release has no supported installers. The request times out after 10 seconds. Only matching Sonante amd64/x86_64 DEB, RPM and Arch installer assets from this repository are shown; source archives are not offered as installers.
