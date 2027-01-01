# Begone 0.5 redesign: draft plan

Draft, 1 January 2027. Nothing here is built yet. See `mockup.html` for the look.

## What was measured

| What | Result |
|---|---|
| Sign-in to Begone starting | 2 min 4 s (11:49:38 to 11:51:42, one sign-in) |
| Loading the saved file list (2.67 million names) | 247 ms with the files already in Windows' disk cache |
| One search | 8 to 11 ms; 59 ms for a single letter |
| Listing drive E again | 2 s with a warm cache; slower after a restart |
| Begone in the tray | 321 MB, plus about 220 MB for its web view |
| The file list's share of that | 121 MB |
| Processor at rest | 0.1% of one core, but 102 s used in the first half hour or so |

So a cache exists and is fast. The wait is Windows starting Begone late, then Begone listing every
drive again at the busiest moment. The bar also doesn't say that it is still loading.

## 1. Speed

- Start from a sign-in task instead of the Run list, which Windows holds back. Measure both; keep the faster.
- Load the saved list before anything else, and the app window's page only when it is opened.
- If someone types before the list is ready, say "Loading your files" and show results on their own when ready.
- Wait until the PC is quiet before listing drives again, one drive at a time, at low priority.
- Find what holds the other 200 MB. Likely the old and new lists held together while re-listing.
- Test reading Windows' change journal without administrator rights (FSCTL_READ_UNPRIVILEGED_USN_JOURNAL).
  If it gives enough detail, re-listing at each sign-in can go.

Targets, from a cold restart: bar usable within 10 s of sign-in, first results within 100 ms,
under 200 MB in the tray with the web view.

## 2. Look

- Near-black (#0c0c0b) and warm white (#f3efe7); light theme is the reverse. Neither pure black nor pure white.
- No green, no blue, no gradients. Amber and red only for warnings. The main button is warm white on black.
- Windows' own file and folder icons in place of the coloured gradient tiles.
- One row height, one corner size per type of control, fewer cards, explanations moved into the table.
- Same palette on the website and new Store screenshots at the end.

## 3. Storage tree

- Space and Clean up become one Storage screen with "All files" and "Can be removed".
- A tree like TreeSize: expand in place, sort by any column. Name, size, share of folder, files, changed, why it can go.
- Arrow keys open and close folders, Space ticks, and ticking a folder ticks what's inside.
- Begone's reasons stay: that is what TreeSize doesn't offer. Removal still goes to the holding area.
- Windows' own clean-up stays as a separate group, because those items are deleted for good.
- Memory uses the same table: apps, expandable to their processes.

## 4. Search

- Right arrow looks inside the selected folder, Left goes back, typing filters within it.
  Right arrow still moves the text cursor unless it is at the end of the text.
- Folders you use rank above ones inside code libraries and extensions.

## 5. Web and AI

- Shown below local results, and first when nothing on the PC matches. Off until turned on in Settings.
- Stage one: open the chosen search engine or AI site in the browser. No key needed.
- Stage two, later: answers inside the bar with the user's own key (kept in Windows Credential Manager) or a local model.
- Text leaves the PC only on Enter. The privacy page and Store description need updating first.
- Stage two also changes the Store age-rating answer about online content, which names AI-generated content.

## Order

Speed, look, storage tree, search folders, web and AI. Each is usable and testable by itself.
Release as 0.5.0. Leave the Store submission now in review alone; submit this as an update afterwards.
