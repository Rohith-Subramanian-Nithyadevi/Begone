# Begone 0.5 progress

Updated as each piece is finished. "Done" means built and tested; the note says how.

| # | Work | State | Notes |
|---|---|---|---|
| 1 | Start soon after sign-in, search ready at once | Built, needs one real sign-in | Search answers 0.3 s after Begone starts, on the real drives. Start-up processor time 102 s to about 5 s. The sign-in task is made, read and removed in a test; how soon Windows runs it can only be timed at a real sign-in. |
| 2 | Lower background memory | Done | 321 + 220 MB to 172 + 145 MB. The 200 MB target is not met: the web view alone is about 145 MB. |
| 3 | New palette, Windows' own file icons | Done | Black and warm white, light theme the reverse. No separator lines and no arrows beside headings. Checked on every screen on Windows. |
| 4 | Storage tree (Space and Clean up in one) | Done | Real C: drive: 886,708 files, 49 findings, 15.3 GB, scanned in 22 s. Fixed on the way: Temp was listed by its short name, so 1.4 GB didn't show in the tree. |
| 5 | Memory as an expandable table | Done | 149 apps on a real PC, grouped, each opening to its processes. |
| 6 | Search: look inside folders | Done | Right arrow opens, left goes back, in the bar and the window. Tested on the real Downloads folder. |
| 7 | Search: web and AI | Done | Off until turned on. Opens the chosen site in the browser; the text goes only on Enter. Answers inside the bar are a later stage. |
| 8 | Website and privacy page | Done, not published | Same palette, new pictures from example data, privacy page covers web and AI. Goes live together with 0.5.0, because it describes features 0.4.6 doesn't have. |
| 9 | Full test on Windows | Done | Every screen on the real C: drive, no errors. 51 app tests and 49 scanner tests pass. GitHub built it and opened it on a clean Windows machine: passed. |
| 10 | Bigger, clearer screens that use the whole window | Done | Larger text, rows and buttons. Overview shows drives, what can be removed and what fills the drive side by side. Icons in the sidebar, shorter wording. Checked from 920 to 1920 pixels wide, dark and light, and on the real C: drive. |
| 11 | Storage bar with the folder below it, one Privacy list | Done | Storage opens with a bar of what fills the drive and its folders underneath; clicking either goes inside, and both change. Back, the path and Backspace go out again. Overview has no empty corner. Privacy is one list with the names Windows uses for each app. |

Releasing 0.5.0 and the Store update wait for Rohith's go-ahead.
