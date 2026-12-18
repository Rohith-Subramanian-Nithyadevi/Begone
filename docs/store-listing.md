# Microsoft Store submission: what to paste where

Everything below goes into Partner Center → Apps and games → Begone → Start submission.

## Pricing and availability

- **Markets:** all markets
- **Visibility:** Public audience, discoverable in the Store
- **Pricing:** Free (no trial)

## Properties

- **Category:** Utilities & tools (subcategory: none, or "File managers" if offered)
- **Privacy policy URL:** https://begone.vercel.app/privacy
- **Website:** https://begone.vercel.app
- **Support contact:** https://github.com/Rohith-Subramanian-Nithyadevi/Begone/issues
- **Product declarations:** tick only "This app has been tested to meet accessibility guidelines" if you
  want to; leave the rest unticked. Begone doesn't use the Store's in-app purchases.
- **System requirements:** Windows 10 version 2004 or newer, x64. Keyboard and mouse.

## Age ratings

Answer the questionnaire: no violence, no user-generated content shared with others, no purchases,
no location sharing, no personal information collected. The result should be **3+ / Everyone**.

## Packages

Upload `Begone-<version>-store.msix` from the GitHub release.

### Restricted capabilities: "Why does your app need these?"

Paste this into the box Partner Center shows for restricted capabilities:

> Begone is an open-source storage cleaner and file search tool for Windows
> (https://github.com/Rohith-Subramanian-Nithyadevi/Begone).
>
> **runFullTrust:** Begone is a desktop app (Rust/Tauri). It scans drives to show what uses space,
> and runs a search bar opened with a keyboard shortcut.
>
> **unvirtualizedResources:** When the user chooses to clean up leftover folders and caches that other
> apps left in AppData, Begone moves them to its holding area, from which the user can restore
> them. With file-system write virtualization on, those moves would only happen in Begone's
> private view and the space would never be freed, so writes must reach the real folders. The same
> applies to the user's startup-app choices in the registry.
>
> **allowElevation:** Some details (Windows Prefetch launch history, folders under Program Files and
> ProgramData) can only be read as administrator. Begone runs as a normal user and asks for
> administrator rights only when the user presses "Restart as administrator"; Windows then shows
> its usual UAC prompt.
>
> Begone never deletes anything on its own: everything goes to a holding area first and can be put
> back. It collects no data; the privacy policy is at https://begone.vercel.app/privacy.

### Notes for certification

> No account or sign-in needed. To test: open Begone, choose drive C: on Overview and press Scan.
> Press Ctrl + Space anywhere to open the search bar.

## Store listing (English)

**Product name:** Begone

**Short description** (shown at the top):

> See where your space goes, clean up safely with undo, and find any file or app with Ctrl + Space.

**Description:**

> Begone shows where every gigabyte on your drive goes, and tells you in plain words why each
> leftover, cache or forgotten app can go.
>
> Most cleaners either show what's big or delete a fixed list of caches. Begone works out who made
> each folder: it matches folders in AppData and ProgramData to the apps you have installed, checks
> when you last used each app, and spots folders left behind by apps you uninstalled long ago.
>
> NOTHING IS DELETED ON ITS OWN
> Everything you remove goes to a holding area first. Put it back with one click, or delete it for
> good when you're sure.
>
> WHAT'S INSIDE
> • Overview: your drive split into Windows, apps, games, your files and more.
> • Clean up: leftovers, caches, logs, temporary files and apps you haven't opened in months, each
>   with its reason and how sure Begone is.
> • Fetch: press Ctrl + Space anywhere to find files, folders and apps instantly. Filter by
>   documents, pictures, videos, music and more, and drag any result straight into a chat, email or
>   upload box.
> • Memory, startup apps, and which apps used your microphone or camera.
> • Pen drives: see what's on them and eject safely.
>
> FREE AND OPEN SOURCE
> No ads, no account, no tracking. Begone collects nothing and works entirely on your PC.
> The source code is on GitHub under the MIT License.

**What's new in this version:**

> Drag results from the search bar into any app. Separate Videos and Music filters. Smoother updates.

**Product features** (one per line, up to 20):

> See what uses space on every drive
> Find leftovers from uninstalled apps
> Plain-language reason for every finding
> Holding area: undo any removal
> Ctrl + Space search for files, folders and apps
> Drag search results into any app
> Filter by documents, pictures, videos and music
> Memory and startup apps at a glance
> See which apps used your mic or camera
> Free, open source, no tracking

**Search terms** (up to 7):

> storage cleaner, disk cleanup, free up space, file search, leftovers, cache cleaner, spotlight

**Screenshots:** use the images in `site/assets/screens/` (1028×749). The Store accepts them as
they are; at least one is required, up to 10. Suggested order: overview, fetch, memory, startup,
mic-camera, pen-drives, settings.

**Store logos:** optional; the package's own logos are used if you skip them.

Then press **Submit to the Store**. Review usually takes 1 to 3 business days.
