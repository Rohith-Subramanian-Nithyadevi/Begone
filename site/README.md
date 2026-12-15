# Begone landing page

A static page (HTML, CSS and a few lines of JavaScript, no build step) in the app's own
look: near-black, the drive colours, cobalt for the next action, and Sitka for the
reasons. It uses Windows' own fonts, so nothing is downloaded on Windows.

- `index.html`: the page
- `styles.css`, `script.js`: look and the screenshot tabs
- `assets/screens/`: app screenshots from a Windows CI runner
- `vercel.json`: clean URLs and caching

Preview locally: `python -m http.server -d site 8000`, then open http://localhost:8000.

Deploy on Vercel with **Root Directory** set to `site` and no framework or build command.

The download button says "coming soon": the repository is private and has no public
release yet. Once releases are public, point it at the latest release.
