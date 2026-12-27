<p align="center"><img src="assets/icon.png" width="128" alt="AMSpace icon"></p>
<h1 align="center">amspace</h1>
<p align="center">Your space. Your focus.<br>A discreet companion for the macOS menu bar, written in Rust.</p>
<p align="center"><a href="README.md">Español</a> · <a href="README.en.md">English</a></p>

AMSpace shows where you are at a glance: numbers, dots or icons per desktop. The active one stands out and the others appear dimmed. Left-click a number, dot or icon to switch to that desktop. Right-click or Control-click for the actions menu.

## Language

The interface supports **English and Spanish**. It follows the order of your preferred macOS languages, falling back to English when neither is supported. Choose **Settings → General → Language → System / Español / English** to override it. **Reopen AMSpace** to apply a change, including native update dialogs.

The choice affects AMSpace only: it does not change macOS, shortcuts or saved layouts. Window titles, application names and personal layout names keep their original text.

## Settings

Settings opens in **General** the first time. Choose **Menu bar** to customize the indicator or **Windows** to preview the border as you adjust its color and thickness. **Tiling** groups scenes, layouts, gestures, tabs and exceptions. **Shortcuts** lists key combinations.

Use **Go to…** to jump to any of 18 destinations. When you reopen Settings on another display, the panel adapts to the available space and keeps your selected section.

### Smart organization and privacy

Open **Settings → Tiling → Smart organization**. Suggestions are off by default. A ★ marks an option you can preview or choose. Suggestions never move windows or change focus automatically.

- **Geometry only** compares the eight built-in templates on the first page for 2–12 slots on the current desktop and display. It rewards a better fit for the tightest window and penalizes moving or resizing windows. This mode neither reads nor records habits.
- **Local learning** counts built-in template choices by app combination and display orientation. Existing tab groups, unknown identities or excluded apps limit template advice to geometry. It also counts app pairs stacked by dragging a window within the desktop or using **Stack with…**. A preference needs at least two choices and a unique winner. Ambiguous targets are left unmarked.
- **Review patterns** shows up to 64 recently used records with app identifiers, orientation and template or a stacking pair, and counts capped at 255. This can reveal which apps you use together. Local macOS preferences have no additional encryption and may be backed up. The engine does not record titles, content, screenshots, usage times or keystrokes, upload data or use an AI model.
- **Exclude app** removes its patterns and retains its identifier to prevent further learning. Use the adjacent menu to remove an exclusion. Turning learning off keeps patterns. **Clear patterns** deletes local counters while keeping exclusions and the selected mode. Turn learning off and clear patterns to stop and start fresh. Earlier backups are unaffected.

## Context

A personal project developed by **Alberto Martín** for his own use, using **Astra** and **Qwen 3.8 Flash Next**. The application supports Spanish and English. Optimization and minimal resource use are top priorities: it is designed for my laptop and my desktop workstation with two monitors, one landscape and one portrait. That setup guides the design, but does not imply universal compatibility or the best possible performance on every machine. [VALIDATION.md](docs/VALIDATION.md) records measurements, scenarios actually tested, and their limits.

- Instagram: [@amartinro](https://www.instagram.com/amartinro/)
- X: [@amartinro](https://x.com/amartinro)
- GitHub: [amartinrojarvis](https://github.com/amartinrojarvis)
- Other websites by the author: [tufotoyvideopromocional.es](https://tufotoyvideopromocional.es/) · [iaparafilmmakers.es](https://www.iaparafilmmakers.es/) · [vilens.es](https://vilens.es/)
- Contact: [a.martinro@gmail.com](mailto:a.martinro@gmail.com)

## Features

- **Current desktop.** Three modes: Dots, Numbers and Icons. 30 native icons (work, code, video, photography, communications, audio, tasks, etc.) and the option to keep a number on each desktop. The active one stands out in white in dark mode; the color adapts to the system appearance. From ten desktops it compacts to `3 / 12`.
- **Menu bar actions.** Left-click to select a desktop. With more than nine desktops, the compact indicator opens a list. Right-click for Settings, Check for Updates, Pause/Resume Tiling (if enabled), Installation and Help, and Quit.
- **Show or hide desktop items.** On macOS 14 or later, the AMSpace right-click menu has separate controls for **Finder icons** (files, folders and disks) and **widgets**. **Option-click** and **Settings → Menu bar → Desktop icons** only affect icons. Each command changes the native setting for the current mode (standard desktop or Stage Manager) without moving files or restarting Finder. If macOS reveals the items in **Show Desktop**, return to the normal view.
- **Desktop preview.** Holding the cursor over an indicator shows a thumbnail of the window layout, with its applications' icons. Compact, translucent popup, without capturing content or requiring Screen Recording. Disabled in Menu bar. Available with individual indicators (up to nine desktops).
- **Active window border.** Inner outline with no separation, with corner radius read from the system, mouse-transparent, free color or four palettes and thickness from 1 to 6 points, in steps of 0.5.
- **Focus under cursor.** Activates the keyboard of the window after the mouse stops for about 240–390 ms, even between windows of the same application, without changing their order. Paused while dragging or holding ⌥, and it skips AMSpace's own windows. Leaving its settings with the cursor lets you focus another app.
- **Bring to front.** Independent setting, initially off: in addition to focusing, it raises the window above the others.
- **Optional mosaic.** Layouts per desktop, grouping of windows into tabs, drag with preview and floating windows via a configurable shortcut.
- **Status notices.** When restoring a scene, a card with an icon shows whether AMSpace is still working, has finished, or has left some windows unplaced. You can keep using the active window without dismissing it.
- **Mission Control.** The border panel hides with the desktops view and reappears when returning to the desktop.
- **Login.** Registration with `SMAppService`, managed by macOS. Initially off.
- **Updates from the app.** Installed version, manual check, optional daily notices, verified download and restart via Sparkle.
- **About.** Authorship by Alberto Martín and links to Instagram and X: [@amartinro](https://x.com/amartinro).
- **Persistent preferences.** No account and no telemetry. It only connects to GitHub when checking or downloading updates; Sparkle uses helpers during installation.
- **Custom icon.** A rounded window with a highlighted space; vector sources and an `.icns` version are included.

The border, the focus and the tiling are initially off: enable them once you have granted Accessibility.

## Install

Requires **macOS 13 Ventura or later**. [**Download the latest installer**](https://github.com/amartinrojarvis/amspace/releases/latest/download/AMSpace-installer.dmg). **Apple Silicon required**. For Intel, download [AMSpace 1.2.11](https://github.com/amartinrojarvis/amspace/releases/tag/v1.2.11). See the news and files of the [official release](https://github.com/amartinrojarvis/amspace/releases/latest).

The current distribution is signed **ad hoc**, without a Developer ID certificate or Apple notarization. A downloaded file may require explicit authorization in Privacy & Security. Do not disable Gatekeeper or SIP; you can also build it locally.

Open the **DMG**, drag AMSpace to **Applications** and read **Léeme primero.rtf** before opening the installed copy. The window explains the steps and the required permission. See the [installation, permissions and privacy guide](docs/INSTALLATION.md). The [ZIP](https://github.com/amartinrojarvis/amspace/releases/latest/download/AMSpace-arm64.zip) is also available.

1. Open AMSpace. It only appears in the menu bar, with no permanent Dock icon.
2. Right-click the menu bar indicator and choose **Settings…**.
3. Press **Accessibility…** and authorize AMSpace in **System Settings → Privacy & Security → Accessibility**. If it does not appear, add it with `+` from Applications.
4. Return to AMSpace's settings and enable Border, Focus or Tiling whenever you wish. If macOS asks to restart the app, quit and open it again.
5. Enable **Open at login** if you wish. macOS may ask to confirm the login item.

**The desktop indicator works without Accessibility; switching desktops with a click requires that permission.** Only “Hide desktop transitions when moving windows” requests Screen Recording. Input Monitoring is not required. Accessibility is used to query windows, receive focus changes, activate windows and send the native switch to the requested desktop.

If Border, Focus or Tiling was already enabled, granting Accessibility reactivates those features without moving, opening or closing another window. Disabled or paused features remain off.

## Update from AMSpace

In settings → **General**, press **Check now**, review the news and choose **Install update**. AMSpace downloads, verifies the signature, replaces its package and restarts keeping your preferences. If there is nothing new, it says so. You can enable **Check for updates automatically** to receive daily notices; nothing is installed without your intervention.

The **About…** menu includes the version, authorship and version history. The Ed25519 signature protects both the catalog and the files; the private key stays in the developer's Keychain. It is independent of Apple's signature: while the packages are ad hoc, macOS may require renewing Accessibility after updating them.

## Build

Install the Xcode command line tools and Rust with Cargo. Then:

```sh
git clone https://github.com/amartinrojarvis/amspace.git
cd amspace
./scripts/check.sh
./scripts/bundle.sh
open dist/AMSpace.app
```

Apple Silicon build

```sh
rustup target add aarch64-apple-darwin
./scripts/bundle.sh
```

Run the E2E suite with `./scripts/e2e.sh dist/AMSpace.app/Contents/MacOS/amspace` after building. It requires a graphical session and Accessibility, uses disposable windows and checks that preferences remain unchanged. Scenarios that switch Spaces or inject global input require explicit opt-in and the normal app to be closed. These do not replace physical testing on other displays or machines. [Scenarios, reports and prerequisites](docs/DEVELOPMENT.md).

To generate the guided installer from that bundle: `./scripts/dmg.sh`. It produces `dist/AMSpace-installer.dmg` and needs a Finder session during packaging. The end user needs no development tools nor Automation permission. [Installation and permissions details](docs/INSTALLATION.md).

The running application is Rust + AppKit/Core Animation. `scripts/icon.swift` and `scripts/dmg-background.swift` are development tools to draw the icon and the installer background; they are not part of the executable. The packaging downloads Sparkle 2.10.1 from its official repository and verifies a pinned SHA-256 before integrating it. The direct Rust dependencies are `objc2`, `objc2-foundation`, `block2` and `libc`; the versions are pinned in Cargo.lock.

To regenerate the icons: `./scripts/make-icon.sh`. Local builds use ad hoc signing by default. For Developer ID signing and notarization, see [Apple signing](docs/UPDATES.md#firma-de-apple).

## Usage and behavior

Left-click selects the pressed desktop; pressing the current desktop does nothing. Choose **Settings…** from the right-click menu to open it without switching desktops. Navigation does not open Mission Control and respects the natural scrolling setting. For a distant destination it walks through the intermediate spaces and confirms each change. The automatic focus and the border pause during that transition. Navigation does not change shortcuts or system settings.

Settings are organized into **Windows**, **Menu bar**, **Tiling**, **Shortcuts** and **General**. In Menu bar choose Icons and configure each desktop with its menu; you can mix symbols and numbers. Choices are saved per desktop ID, not by position, to follow it when reordered. A new desktop gets its own initial choice.

The window uses the screen's available area and every page uses the available width, without shrinking text or controls. Long pages and the desktop list only need scrolling when their content does not fit.

In Windows, **Focus follows the cursor** moves the keyboard focus; **Bring to front** separately controls the raising. A partially covered window can receive the keyboard when passing over its visible part without moving the windows covering it.

| State | Indicator |
|---|---|
| Desktop 1 of 3 | `1 · ·` |
| Desktop 2 of 3 | `· 2 ·` |
| Ten or more desktops | `2 / 12` |
| Full-screen application | `▣` |
| Desktops API unavailable | `—` |

The numbers are relative to the normal desktops of the screen containing the pointer, in Mission Control order; if the pointer does not resolve, the screen of the WindowServer active desktop is used. With per-screen Spaces, each monitor numbers its own desktops. Full-screen windows are not counted as normal desktops. The order may change if macOS has reorder Spaces by recent use enabled.

The border follows the window focused by AMSpace and respects its position in the stack; outside that tracking, it uses the front normal window of the active application; it distinguishes windows of the same app and receives creation and close events. It does not surround AMSpace's own settings window.

The settings support keyboard navigation and Accessibility labels. With the app active: `⌘,` opens settings, `⌘W` closes its window and `⌘Q` quits. Closing the settings leaves the indicator working.

In **Settings → Tiling → Default layouts**, choose one of the eight built-in layouts for landscape displays and another for portrait displays. Each display uses the orientation of its usable area, including when transferring a window to another desktop or monitor. Both initially use Spiral. Explicit desktop/display choices, including saved distributions you have applied, take precedence and are not replaced when these defaults change. Desktops without their own layout adopt changes through the existing reconciliation; changing defaults does not move windows while tiling is disabled or paused.

**Animate placements** (`tile.animate`) controls decorative transitions. macOS **Reduce Motion** does not overwrite your saved preference. **Border on re-selecting the desktop** (`flash`) independently controls the red confirmation when choosing the active desktop again.

In **Settings → Tiling**, enable **Gentle bounce when resizing** for a brief recoil of up to five points when tiles change size or you release an edge already in position. It defaults to off. Disabling **Animate placements** or enabling macOS **Reduce Motion** suspends it without changing your preference.

If a window won't tile, select it in its app and open **Settings → Tiling → Inspect window…**. The sheet explains permissions, app exceptions, floating state, size limits or pending discovery. It never applies a remedy by default and rejects it if the active window changes.

The picker uses application icons without capturing documents. Scene cards summarize primary-display windows and groups; keyboard selection supports Increase Contrast. Notices request VoiceOver announcements without taking focus.

**Work Scenes → Save current variant** updates the selected scene for one display (Laptop) or multiple displays (Station). Both variants share a name and a shortcut. Only the visible desktop of the **macOS main display** is captured and restored, regardless of pointer position. A single modern variant adapts to the current main display. Legacy scenes require a matching display; otherwise explicitly save a variant. Connecting a display never applies a scene. The confirmation counts windows to reuse, open or minimize; no documents are closed.

**Settings → Shortcuts → Undo layout change** restores the last template, grouping or scene placement of this session. Its global shortcut is optional and configurable. Undo never closes apps opened during a scene load. If the desktop, windows or their positions have changed, it can decline rather than overwrite your work.

### Background activity

Enable **Settings → Windows → Background activity** and grant Accessibility. This works independently of tiling. Pausing tiling also suspends automatic moves. Turn off **Move windows already on screen** to keep alerts without moving windows after they appear.

When a background app creates a window, AMSpace can send it to the hidden desktop shared by its other identifiable windows. For a newly launched app, a direct parent process with a clear desktop can also establish the destination. System launch services sometimes obscure the caller.

Use **App rules** to assign a receiving app such as GridCraft to a desktop. The list includes running apps and saved rules. This also applies to windows you open yourself. If an agent needs a window in the foreground, select **Never move** for the receiving app to exclude it from background moves. Select **Automatic** to remove a rule.

Choose **Pulse and dot**, **Dot** or **No alert**. Reduce Motion suppresses the pulse. Visiting a desktop clears its dot. With alerts and previews enabled, hovering can highlight the new windows.

Only standard resizable windows can move to a hidden desktop on the same display. Windows already on hidden desktops may trigger an alert in place. AMSpace stays on your current desktop. macOS may still show or activate the window before delivering the event.

Agents that control how a file opens can call `dist/AMSpace.app/Contents/MacOS/amspace --open-from "$SOURCE_PID" "$ABSOLUTE_PATH"` from a local build. A source bundle ID also works. This requests a background launch via `open -g` even if AMSpace is unavailable. The exit status reports whether macOS accepted the launch. Other apps must explicitly integrate this command. Window placement and the ability to automate a background UI depend on the receiving app.

### Tabs and helpers

- **Right-click or Control-click on a tab:** **Place in…** chooses its independent position; you can also detach from the group, make floating, move to another group of the same desktop and screen, or close the window. Closing respects the applications' save confirmations; it does not force their termination.
- **Configurable shortcuts in Settings → Shortcuts:** previous tab, next tab and detach the active one. Initially off; their proposed combinations are `⌃⌥←`, `⌃⌥→` and `⌃⌥D`. Editing rejects internal conflicts without losing the previous configuration.
- **Pause Tiling:** button always visible in the Settings sidebar and an action in the tabs menu. It keeps the layout, cancels pending placements and stops its timer and drag monitor. While paused, windows are not reorganized or moved from AMSpace. Border, focus and desktop navigation remain independent. The pause lasts until resuming or closing the app; it does not change the activation preference.
- **Disablable initial help:** installation, permissions, privacy and gestures in a native window. It can be reopened from General → Installation and help. The "Show help on first uses" checkbox controls the initial help, not the error notices.
- **Concrete reasons:** during a drag, an incompatible destination explains its tab limit or minimum size without being highlighted as valid. Rejected operations show a temporary notice even with Settings closed. There is no new polling for the guide, the menus or the notices.
- **Integrated color:** the active tab uses the color chosen for the border, darkened only when needed to keep the contrast of the title and the close. The icon keeps its original colors on a neutral base. The color is computed when the preference changes and applied to the existing controls, without polling nor additional title queries.

Grouping keeps the configurable limit of **5 tabs** by default (2–20), the outer bar and the separation by dragging. Reducing the maximum does not dissolve existing groups.

## Efficiency

- When idle, there is no window polling with automatic focus and tiling disabled. Automatic update checking is optional, initially disabled, and scheduled once a day.
- Spaces is queried when switching desktop, application or screen and when opening settings. With full native coverage, Tiling wakes for events and pending deadlines. Incomplete coverage or missing desktop information triggers a single shared fallback check.
- The border identifies the window by its WindowServer ID. The movement is applied directly from the compositor notification, without redrawing nor waiting for Accessibility. The size updates on the next main-thread turn, with no artificial delay; there is no permanent animation loop.
- Pointer focus wakes on mouse movement or release and checks for a pause using a tolerant 80 ms timer. It parks the timer when focus is confirmed, attempts at that position are exhausted or secure input is detected. If macOS denies event monitors, timed checking remains available.
- "Show desktop", including the active corner, suspends tiling, focus and border. New windows remain floating on return; previous tiles keep their layout per screen/desktop. On recent macOS the WindowManager presentation is detected from the compositor metadata, with an exit check only while active.
- Open menus keep keyboard tracking even when the cursor leaves their area. Modals, Finder Get Info/Inspector, the Archive Utility and the system service panels (copy progress, Open/Save, Safari View) stay outside the mosaic: they keep their own geometry.
- The mosaic animation and the confirmation frame add no polling: the frames are produced by the already existing timer and the frame uses two unique, replaceable deferred deliveries with a new click.
- When AMSpace detects an authentication, permission or payment prompt, it hides its panels and suspends automatic focus, shortcuts and window placement until the prompt closes. Temporary system windows such as file pickers, Quick Look, notifications and progress panels stay out of layouts and scenes. Background notifications let you continue working.
- The **App Store** can present a download confirmation inside its existing window. While the store is in front, AMSpace hides its border and prevents the pointer alone from switching to another app. Click or use ⌘Tab to switch. The main window keeps its place in the layout.
- The focus under the cursor is paused during macOS secure input and respects password fields, modal dialogs and sheets of the active application, also when completing a deferred activation.
- While **Quick Look** has focus in Finder, moving the pointer over the preview or folder does not change focus. Click another file to select it or press Space to close the preview.
- The bar segments keep their native accessible buttons and actions, with direct drawing of their titles to avoid AppKit snapshots causing continuous repaints. The metadata reading reuses constant keys and walks the native lists without copying them into temporary vectors.
- Focus is suspended and the border hidden when the display sleeps, the machine suspends or the session deactivates.
- Optimized build with LTO, symbol stripping and a single codegen unit.

See [VALIDATION.md](docs/VALIDATION.md) for the local measurements and the real scope of the tests; they are not a guarantee for all machines.

## Known limitations

macOS offers no public API to enumerate all Spaces. The `spaces.rs` module queries metadata through private SkyLight functions resolved at runtime. Sending windows to another desktop uses, when available, the WindowManager bridge; its entry is located by exact name in the Mach-O table of the loaded image, without scanning instructions nor modifying memory. It injects no code, it does not modify the Dock and it does not require disabling SIP. If Apple changes those functions or their data, the indicator shows `—` and the rest of the settings remains available. The border also uses private functions to receive window events, query radii and move only its own panel. The border does not modify the geometry of other apps' windows; the mosaic and the moves do adjust it through Accessibility. Because of those dependencies, this version is meant for direct distribution, not for the Mac App Store.

- When adding, removing or reordering desktops without switching Space, the indicator may update on the next application/desktop switch or when opening its settings.
- The geometry and order of the border are read from WindowServer, with AX notifications as fallback if the private API is unavailable. Some apps and macOS versions may expose incomplete metadata or notifications. The code limits the AX wait times.
- The focus applies only to standard windows; dialogs, menus, desktop and AMSpace windows are skipped. Activation and raising are independent. Activating without raising uses optional SkyLight symbols and may be unavailable if Apple changes them; it does not require disabling SIP.
- The border is an independent panel: it is not injected inside other apps. The movement uses a direct compositor path and the resizing is reactive; atomic synchrony with all frames of another application is not guaranteed. Mission Control, Stage Manager, floating-window apps and full-screen animations may present visual transitions. The border does not attempt to integrate with their private animations.
- Login start requires an installed `.app` package. `cargo run` is not an installation method.
- After rebuilding with an ad hoc signature, macOS may require **removing AMSpace from the Accessibility list and adding the Applications copy again**. Toggling the switch off and on does not always renew the saved signature. On recent system versions the panel may be named "Devices and Data Access" ("Control de dispositivos y acceso a datos").

## Development

```sh
./scripts/check.sh                         # format, Clippy, tests and plist
./scripts/bundle.sh             # builds, packages and verifies the signature
dist/AMSpace.app/Contents/MacOS/amspace --diagnose
python3 scripts/benchmark.py <PID> --seconds 20
swift scripts/benchmark-status.swift --baseline # isolated reproduction, seven seconds
swift scripts/benchmark-status.swift            # optimized drawing, seven seconds
```

[Agent guide](AGENTS.md) · [Development and diagnostics](docs/DEVELOPMENT.md) · [Native contracts and regressions](docs/NATIVE_INVARIANTS.md) · [Architecture](docs/ARCHITECTURE.md) · [Validation and manual tests](docs/VALIDATION.md) · [MIT License](LICENSE)

The preferences live in the `io.github.amartinrojarvis.amspace` domain of `NSUserDefaults`. To uninstall: disable login start, quit the app, remove AMSpace from Applications and withdraw its Accessibility permission if you wish.

## Authorship

Created by **Alberto Martín** · [Instagram @amartinro](https://www.instagram.com/amartinro/) · [X @amartinro](https://x.com/amartinro).

[Update publication](docs/UPDATES.md) · [Sparkle License](docs/SPARKLE-LICENSE.txt) · [Focus and window bridge attribution from yabai](docs/YABAI-LICENSE.txt) · [iss gesture protocol license](docs/ISS-LICENSE.txt) · [strafe attribution](docs/STRAFE-LICENSE.txt)

## Send feedback

Open **Ajustes → General → Enviar feedback…** (Settings → General → Send feedback), or use the application menu. A native panel displays a selectable email address. **Preparar correo** (Prepare email) opens a draft in your default mail client: review and send it yourself. Diagnostics are never attached automatically. If no mail client is configured, use **Copiar dirección** (Copy address) and write from your webmail. AMSpace does not send the message or add background services.

## Tiling per desktop

Enable it in **Settings → Tiling** after granting Accessibility. The general switch enables the manager; the second one allows excluding the current desktop. Each desktop keeps its template by ID, even if reordered in Mission Control. Visible screens are managed independently and their usable area (Dock and menu bar) is respected.

- **Spiral (default):** successive divisions in clockwise direction. Old Dwindle preferences become Spiral.
- **Symmetric grid:** balanced rows and columns; the last row uses the full width.
- **Centered main:** main with two thirds of the width, full height, and up to two secondaries stacked on each side. The secondaries alternate left and right; if there are more than four secondaries, the two rows on each side are subdivided. With one window the whole area is used; with two, the free side is reserved to keep the main centered. The apps' minimums and the grid may adjust the proportions.
- **Centered XL:** main with two thirds of the width and three secondaries stacked on each side (seven windows).
- **Vertical main:** centered main with two thirds of the height and two secondaries above and two below (five windows). Those orientations are kept even when applied on another screen.
- **Main and secondaries:** main window at 60 % of the width and a column of secondary windows; it stacks on vertical screens.
- **3 / 4 divisions:** three or four columns on a horizontal screen and three or four rows on a vertical one. If there are fewer windows, they occupy the available divisions without gaps; if there are more, they are distributed within them.

Drag a tiled window by its title bar to swap it with the slot of another window on the same desktop. The template's virtual grid is respected, even near its edges and after choosing it from the shortcut: no new divisions are created during that repositioning. The preview shows the destination slot and matches the result on release. If the minimum sizes do not allow the swap, the previous layout is kept. In a move between monitors, smart placement still offers arrival divisions on the edges.

With **Group as tabs** enabled, dropping in the top third of a slot adds the dragged window to that slot as one more tab: the two share a single slot and one of them is visible, the other keeps its exact geometry so that selecting it causes no second adjustment. Dropping in the lower two thirds still swaps slots as always. The strip lives in the mosaic model; each application's native tabs (its `AXTabGroup`) still use their own mechanism.

**Stack without dragging.** If an app makes it hard to grab a window, activate it, right-click the AMSpace indicator and choose **Stack with…**. For example, with Brave active, choose ChatGPT. Both windows must be tiled on the same desktop and display with grouping enabled. Reopen the menu if the focus or layout changes while you choose.

**Drag privacy.** While Tiling is active, AMSpace passively observes primary button presses, drags and releases. This listener does not intercept clicks, listen for keystrokes or record pointer paths. Guides require actual window movement. Selecting text or moving the pointer alone does not activate a destination.

When dragging between slots in the same layout, the destination shows **both drop zones at once**: “Apilar como pestaña” (Stack as a tab) in the top third and “Intercambiar posiciones” (Swap positions) below. A divider marks the actual boundary, the active zone is highlighted, and icons scale up to **72 pt**, adapting to small slots. Actions that cannot fit are marked unavailable. The overlay does not intercept the mouse or change drop rules.

From version 0.9.8 the tabs sit in a translucent dark bar of **22 points**, **above the window's top edge**, with 4 points of separation. The mosaic reserves that space inside the slot: it does not cover the application's controls, the neighboring windows nor the menu. The active tab is highlighted; single-window groups recover the full height.

Click a tab to activate and raise its window. **Drag within the strip to reorder it**: an insertion marker shows the destination without changing the active window or its size. **Outside the strip, choose a slot in the template**: the preview follows the pointer and releasing confirms that position, including an inactive tab. You can drop it directly into another display's visible tiling layout, even if it is empty; there is no need to detach it first. The top third of another slot groups it there when **Group as tabs** is enabled; the lower part places it as an independent window. Only proposals respecting application minimum sizes and group capacity are highlighted. Returning to the strip still reorders; releasing outside a valid drop area cancels. Movements below 6 points remain clicks. Scroll horizontally when titles do not fit; while dragging, moving the pointer near either end scrolls the content. Groups and tab order last for the session and are not saved in templates.

The **tab grip** and hand cursor show where to grab it; dragging the title also works. Hold **⌥** outside the strip to place it independently even in the top third; releasing ⌥ restores normal grouping. The release event's modifier decides, not the last hover. The floating zone and reordering keep their existing behavior.

As an alternative to dragging, **Place in…** offers every final position in the template. Positions that cannot fit display their reason and are disabled. If the layout or usable area changes while the menu is open, the stale choice is rejected rather than placing the window somewhere else.

You can also drag a tab onto **Make floating**, at the top center of its group's display, and release: it leaves the group using the floating size and centering. This works even when another tiled slot would not fit. Returning to the strip before releasing still reorders. **Top zone: floating / tiling** disables that destination.

Tab strips retain their panels and controls on their group's desktop through the Space-switch pause. macOS handles visibility on each desktop. If native membership cannot be verified, the safe transition-hiding behavior remains; an interactive strip is never deliberately left on another desktop. Pausing Tiling, Show Desktop and Mission Control still hide strips.

From **0.9.9**, each tab includes a **×** to request the close of its window, not only to detach it from the group. The application's normal close is used, without forcing the exit nor discarding documents. If the tab was hidden it is selected first, to show any save notice. Canceling that notice keeps the window; the tab is only removed when the close is confirmed. Releasing outside the × cancels the click.

In **Settings → Tiling → Maximum tabs** the limit per group is configured: **5 by default**, between 2 and 20. Reducing it does not undo existing groups: it prevents adding new members to those already at the limit.

From **0.9.10**, left alignment with 8 points of margin by default, or centered from **Settings → Tiling → Tab alignment**. The translucent dark background is limited to the strip, with rounded corners, faint border and discreet shadow. The × is shown on the active tab and when hovering the others, without displacing the title nor changing the close area. The tracking uses native events, adding no polling nor continuous animations.

You can drag between visible monitors, even with different orientations, resolutions and scales. Each monitor/desktop pair keeps its own tree; the usable area in macOS points is used and the Dock, menu and margins are respected. Spiral and Main begin stacked on vertical screens. The layouts are also separated when macOS shares a Space between monitors. You can also send the active window to another desktop from Shortcuts, when macOS supports the native bridge. Floating windows stay outside this placement until explicitly returned to tiling.

**⌃⌥Space** opens the semitransparent picker on the cursor's monitor. It shows the eight templates with thumbnails adapted to that screen, plus one card per saved template, and a real-size preview with the current windows. Hover the mouse, use the arrows or press 1–8 (9 and 0 for the first two saved) to preview; click or press Return to apply. Esc, another tap of the shortcut or a click outside the panel cancel. The thumbnails of the built-ins are examples, while the large preview uses the real windows. The options that do not meet the minimum size or the number of windows appear disabled. Configure the combination in **Shortcuts → Template picker**. The choice is saved per monitor and desktop, also if several monitors share a Space. There are now 54 keys (letters, numbers, F1–F12, arrows, Space and Return) and 12 modifier combinations. In **Shortcuts → Suggestions… → Find free shortcuts**, AMSpace queries the system shortcuts and tries exclusive global reservations on that Mac. Choose a suggestion and press **Use suggested**; it is reserved again when applied. The check cannot enumerate all internal shortcuts of other apps. The suggestions must be searched on the computer where they will be used.

With many saved templates, the gallery scrolls vertically instead of shrinking cards until they become unreadable. Arrow-key navigation keeps the selected card visible, including on portrait displays.

**⌃⌥T** toggles the active window between floating and tiled. In the settings you can choose modifiers and key among the available combinations. Carbon registers the shortcut so it does not reach the focused application simultaneously; a conflict is indicated in settings. A floating window stays floating when moved or resized: only an explicit action returns it to tiling. Disabling the manager or excluding a desktop restores the saved geometry of its windows.

You can also **drag a window to the card that appears at the top center of the display**: it shows **Make floating** or **Return to tiling** according to its current state. Move the pointer inside; the card highlights and **releasing confirms**. Leaving cancels that action: the ordinary placement/stack/swap behavior remains available elsewhere. It appears only during a real window move, not content selection or resizing. This replaces shaking and can be disabled in **Settings → Tiling → Top zone: floating / tiling**. It reuses existing animations and adds no idle timer.

If a new window cannot fit in the layout at its minimum size, you can still drag it to **Make floating**. The other windows stay in place. This works with all eight templates.

If the template cannot accommodate it, the window stays floating and a notice explains why; its position is preserved instead of forcing an unreadable size.

Explicitly floating a window through the shortcut, the top drop zone or a tab's menu centers it within its display's usable area and adjusts its size: small windows grow, while very large windows leave a visible margin, subject to the application's own size limits. This adds no polling or timers. Windows opened during Show Desktop become floating without this repositioning; previously floating windows keep their state and geometry when returning to the mosaic.

The border and the focus under the cursor keep working; the mosaic does not activate nor raise windows when distributing them. Dialogs, non-resizable windows, minimized, full-screen, own windows and windows assigned to all desktops are excluded. Some applications impose minimum sizes: the divisions are adjusted keeping the template, including Spiral. If it does not fit, the picker disables it and the settings show a notice; use another template or leave that window floating.

This is a native adaptation of the interaction of [Omarchy/Hyprland](https://github.com/omacom/omarchy/blob/master/default/hypr/bindings/tiling.lua), not a Hyprland compositor: it does not include pseudotiling, scratchpads or all its shortcuts. Templates and settings persist; the active tree, order, groups and floating windows are session state.

### Resizing and floating apps

Drag an edge or corner of a tiled window: macOS controls the window during the gesture and AMSpace computes the divisions from its initial geometry. If you enable **Preview when resizing**, it shows the proposed split; on release it confirms the proportion and places the neighbors. The outer limits stay fixed and each application's minimums are respected, besides the minimum of 120 × 90 points per sheet. Selecting a template, even the current one, rebuilds its initial split. Closing a window keeps the adjusted proportions of the other divisions; its sister takes the freed slot.

**Settings → Mosaic → Magnetic edges** is on by default. The filament marks a fixed **one third, halfway or two thirds** position, vertically or horizontally, if the split fits. Bring the real window edge close and it springs toward the guide; keep pulling and it eases back toward the pointer. The filament can fade, but never follows or draws over the window edge. An explicit grid keeps its discrete steps. A supported trackpad may give a haptic tick. **Reduce Motion** removes the bounce and flash; turning the magnet off leaves preview and neighbor settings unchanged.

**Adjust neighboring windows while dragging** is separate from the guide and magnet, and off by default. With it off, neighbors wait for release; when on, the tiler can adjust visible neighbors during the gesture. If an app does not accept provisional adjustment, AMSpace preserves native dragging and verifies the split on release.

In **Mosaic → Floating apps… → Add application…**, select an installed application. The list allows removing rules and is kept between restarts. Each rule is identified by the application's bundle ID and is applied when the manager incorporates a new window; it does not retroactively modify those already managed. The shortcut or top drop zone can return a specific window to tiling without removing its application's rule.

The manager checks the real geometry when readjusting: an interrupted animation does not leave its destination marked as completed. The expansion is reapplied after placing the window, avoiding sizes limited by its previous position. When removing tiles, the remaining ones occupy the full usable area, respecting the margins and gaps. If a division produces tiles too small, their proportions are adjusted within the chosen template; the limits imposed by applications are notified without retrying indefinitely.

The tiler wakes for events and outstanding deadlines. AMSpace shortcuts do not wait for pointer movement. When another app changes geometry from its keyboard, AMSpace follows the window change rather than monitoring the keys you type. Full native coverage needs no idle tiling timer; partial coverage uses a shared fallback, not a timer per window. The macOS compositor presents the windows. AMSpace neither captures nor duplicates their contents.

### Virtual grid and saved layout

In **Mosaic → Grid and layout…** you can enable snapping to a virtual grid. Initial values: **120 columns × 6 rows**, configurable between 2–240 columns and 2–60 rows. Press **Apply grid** after editing. The shared divisions are adjusted, respecting gaps and minimum sizes, not each window separately. If an alignment does not fit due to the minimums of a subtree, the minimum prevails.

**Save layout** keeps the layout, proportions, structure and grid per desktop. **Restore layout** uses logical positions and requires the same number of windows; it does not distinguish applications.

In **Settings → Tiling → Manage scenes…**, name the arrangement and click **Save current scene**, or press Return. Scenes save the compatible windows on the **macOS primary display’s visible desktop**: actual frames, floating windows, layout and AMSpace group tab order and active tab. Pointer and Settings locations do not determine the primary display.

Choose a scene in the picker, click **Load** in the library, or assign a global shortcut. AMSpace asks before applying it to the desktop currently visible on the primary display. It does not switch to the original desktop.

AMSpace reuses compatible windows on that desktop, prepares missing windows where safe, and minimizes extras only on the primary display without closing documents. It does not take windows from secondary displays to complete a layout. App-internal tabs and document contents are not captured.

Repositioning the windows of a snapped grid keeps their slots and proportions; it swaps or reorders which window occupies each slot. Resizing from an outer corner adjusts the opposite internal division keeping the screen limit, including the case of one left window and two stacked on the right.

On a Space change, the manager preserves the mosaic and waits for the native transition and stable membership before writing. When moving a window, it removes the source leaf only after macOS confirms the destination; an incomplete inventory does not mean the window closed.

In Spiral, new windows continue the turn of the last division, even if another window has the focus. The adjusted sizes and the turn direction are kept after closing windows. The application does not automatically replace Spiral with Grid: if the minimums do not fit, it shows a notice. You can rebuild the initial shape by choosing **Spiral** again in the template picker.

The settings use lateral navigation: Windows, Menu bar, Mosaic and General. Mosaic shows the eight templates as cards with thumbnails and direct selection. In Menu bar you can apply a color background to the widget: blue, sage, lavender, sand, pink or gray, with the Kairos Monitor palette and transparency. "No color" keeps the previous appearance. The background is saved per user and uses a static native layer, without timers nor additional images.

All templates allow adjusting the shared divisions by dragging edges and corners. The positions keep the adjusted sizes when you swap the windows. In Centered, Centered XL and Vertical main, the divisions bounding the main move symmetrically to keep it centered. The applications' minimums and, if enabled, the snapping grid are respected.

## Global shortcuts and window moves (0.7)

The **Shortcuts** section gathers the combinations of the picker, floating window, desktop switch and window moves. The new navigation shortcuts are enabled with their own switch; they are initially off. The previous Mosaic shortcuts are kept.

| Action | Initial combination |
|---|---|
| Go to desktop 1–9 of the primary screen, from any screen | ⌘1–9 |
| Send the window to desktop 1–9 of its screen | ⌃⌘1–9 |
| Send to the left screen | ⌃⌘⌥← |
| Send to the right screen | ⌃⌘⌥→ |
| Toggle floating/tiled | The existing combination is kept; initially ⌃⌥T |
| Template picker | The existing combination is kept; initially ⌃⌥Space |

Left and right shortcuts use display edges. They skip monitors directly above or below the current one and favor side displays that overlap it vertically. They stop at the edge of the arrangement and avoid sending windows to a display showing a full-screen app.

Each press checks Mission Control’s current desktop order. AMSpace cancels the move if that order is incomplete or ambiguous. When moving a window between displays, it waits for Accessibility and WindowServer to agree on the new position before confirming arrival.

When you send an untiled window to a narrower display and use the opposite shortcut to bring it back, it regains its original size and position if it fit inside the work area. AMSpace remembers only the last confirmed move in this session. It respects any changes you make to the window on the other display and checks that both desktops and work areas still match.

When you reopen AMSpace, Tiling recognizes the order and dividers of individual windows that already match the desktop’s template. Save a work scene to recall a specific set of apps and groups.

Desktop navigation shortcuts always control the **primary screen**, regardless of the focused window or pointer position. The indicator and its clicks still follow the pointer's screen. Window-move shortcuts continue to use the active window's screen as their source.

**Prioritize AMSpace shortcuts**, initially off, filters only the configured combinations before they reach the applications. The state indicates whether it is active, suspended or whether normal reservations were used as fallback. It does not guarantee absolute priority over macOS, secure input nor other interceptors. No texts nor keyboard history are recorded. Duplicate combinations within AMSpace are rejected keeping the previous settings; the normal reservations show how many combinations are unavailable.

**Keyboard moves on macOS 27.3 or later.** Use your normal shortcut with an active window. AMSpace does not move the pointer or click the title bar. With return to origin enabled, it can send a single unassigned window without switching desktops or capturing the screen. The destination layout reconciles on entry.

With several windows, uncertain ownership or follow enabled, the Dock carries the selected window. Enable the Mission Control shortcut for the destination desktop (Command or Control and its number) for a direct jump. Otherwise enable Control and the arrow in the direction of travel and keep the pointer on the window’s display. AMSpace leaves these settings unchanged.

You can move the pointer. Wait until the transition ends before typing or clicking. The active desktop changes during the move, and an interruption may leave another desktop visible. The Settings footer shows the optional Screen Recording permission alongside Accessibility. Request access there and enable **Settings → Shortcuts → Hide desktop transitions when moving windows** to use it. AMSpace temporarily displays an in-memory image of the source screen excluding the chosen window, then discards it. It does not save or upload the image. Without permission or if the capture cannot be prepared in time, the move stays visible.

**When sending to another desktop, stay on the origin** is initially enabled. Uncheck it to follow the window, after macOS confirms its move. The operation checks identity, window type, location and destination availability. Windows pinned to several desktops, dialogs, full-screen and secure input are rejected. The moves have a bounded deadline, without repeated re-sends between Spaces. The arrival is confirmed before confirming the mosaic model; a failure leaves the model without that proposal and the normal reconciliation checks the real state.

The origin frees the slot after confirming the arrival. The destination keeps its template, grid, proportions and existing windows; a copy is validated before requesting the move. The earlier native bridge attempts to arrange a hidden destination without activating it. Applications that reject that placement are reconciled on entering. The floaters remain floating. The function depends on macOS accepting the native bridge; if unavailable, it is indicated in Shortcuts. It needs no SIP disabling nor code injection.

The desktop switch keeps the native stepping mechanism, also for the shortcuts. Jumping from 1 to 3 may walk through 2; a selection that only changes the reported number without changing the real presentation is not used.

## Custom templates (0.8)

[Latest release and notes](https://github.com/amartinrojarvis/amspace/releases/latest).

Version 0.8.0 adds **Mosaic → Grid and templates**: write a name and press **Save current** to keep the divisions and proportions of that screen. Choose a template to see its preview and apply it to another desktop with the same number of windows in the mosaic. The applications are not opened automatically; the destination's grid is kept. You can delete layouts without modifying the applied mosaic. The quick copy per desktop remains available.

Version 0.8.1 extends the ⌃⌥Space picker to those saved templates: each one occupies a card with its name and its thumbnail, previews with the real windows and applies with Return or click. Only those with the same number of slots as that screen's mosaic and that fit in its usable area are enabled.

In 0.8.2, the indicator and the ⌘1–9 shortcuts began following the numbering of the monitor containing the pointer. Now only the indicator keeps that behavior: navigation shortcuts control the primary screen from any screen. Versions 0.8.3, 0.8.4 and 0.8.5 leave the mosaic settled with a single write per window when returning to a desktop: each window keeps its slot from the first scan, without the previous visible double adjustment. 0.8.6 lowers the timer to 0.25 s at rest with a single compositor list per frame; 0.8.7 also covers the transient lists with a gap in the middle or an extra provisional id after several gestures; 0.8.8 shares a single native membership reading per frame, bounds the burst of incomplete readings and makes the learned minimum converge, and 0.8.9 extends that memo to the native tab group.

Version 0.9.0 makes the mosaic's interpolated batch toggleable (**Animate placements**, `tile.animate`: with 0 there is a single write per window and the repair timer), draws the re-selection frame with softly rounded corners over the `visibleFrame` so its four sides are seen under the menu bar (**Border on re-selecting the desktop**, `flash`) and adds the system service panels —copy progress, Open/Save and Safari View— to the permanent floating applications, which keep their own geometry.

Version 0.9.1 also draws that frame when the move of a window does not change destination (the window was already on that desktop), so the absence of native slide still has visible confirmation. The other move notices show only their text.

Version 0.9.2 shortens the fixed deadlines that mark the visible latency, adding no polls: the verification of a final write and its single retry drop to 60 ms, the re-entry barrier admits two matching samples during 60 ms, the pause after the desktop notice drops to 400 ms and with it the border's, and the settling by step and the hidden placement retry stay at 120 ms. The timer rhythm does not change (1/60 s with movement, 80 ms with verification or settling in flight, 250 ms at rest).

The version also protects the edited layouts when switching Space on another monitor and when an app is slow to answer AX. When no other modifier has been configured, the send uses **⌃⌘1–9**; the group must be enabled in Shortcuts. General includes **Copy diagnostics** of the open instance. The state of the physical checks is in [VALIDATION.md](docs/VALIDATION.md).

Version 0.9.3 adds the **mosaic tab groups**: when dropping in the top third of a slot, the dragged window joins that slot as one more tab and the two share a single slot of the tree, without splitting the screen nor losing the adjusted proportions. The **Group as tabs** switch (Mosaic, key `tile.groups`, absent = 1) enables or disables that intention for the following gestures. Closing the visible tab promotes its sister in the same rectangle, and selecting a native tab still reuses the already existing sheet.

Version 0.9.4 draws those strips and the intention icons. Each group shows its card with the icon and the title of each tab, with the active one highlighted, and the drag destination is announced with a system symbol: stacked or swap.

Version 0.9.5 refreshes the Accessibility permission line on each frame of the Settings window timer, so the circle fills as soon as the permission is granted in System Settings, without touching any control.

Version 0.9.6 added checks for missing objects in Sparkle, but did not resolve icon ownership correctly. 0.9.7 retains the borrowed result of `icon` and converts `AXTitle` while its object is still alive; it adds selection from the strip and fixes the shared geometry and the transitions of the group model. The validation and its limits are recorded in [VALIDATION.md](docs/VALIDATION.md). It is published by user authorization; the native AX check remains to be completed.
