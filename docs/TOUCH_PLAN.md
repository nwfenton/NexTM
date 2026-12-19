# Touch interface for Android: plan and decisions

This plan comes from looking at all 16 reference pictures (01, 02, 04 to 17; there
is no 03), the brand sheet, and the code. **It was approved with the changes in
section 5, and built (version 1.1.0; later changes are in 1.2 and 1.3).**

## 1. How it will be built

* **One program, two layouts.** The window is drawn by one function today
  (`ui()` in `src/ui/mod.rs`): menu bar, toolbar, side panel, tab strip, page,
  status line. A new setting, **Interface = Touch or Desktop**, chooses between that
  and a new function that draws the Touch layout. Both call the same code for
  pages, search, notes, history, cart, printing and so on, so nothing is copied.
* **Android first.** The plan was for Android only. Since version 1.3 every system
  offers the switch (View → Interface); Android starts on Touch and a computer
  starts on Desktop, so the Windows program looks the same until Touch is chosen.
* **Switching at once.** The open manual, tabs, pages, scroll positions, history,
  search and cart live in the program, not in the layout, so a switch only changes
  what is drawn. The choice is saved with the other settings.
* **Where you switch.** Touch: Settings page, a card "Interface" with two round
  buttons, same style as the reference settings picture. Desktop: **View → Interface**
  and a row in the Settings box.
* **Colours** only from `theme.rs` (new named constants where one is missing, such as
  ink, drawer dimming and the white pill). No colour values in layout code.
* **Work on a new branch** `touch-ui`, one commit per stage, nothing merged or pushed.

## 2. Where everything goes

| Reference | NexTM Touch layout |
|---|---|
| Top bar (menu, title, WP number, search, tab count) | Night Blue bar, 64 dp, as described; the search pill searches the whole manual and opens the Search panel with the results |
| Bottom bar (back, forward, Next, ...) | Night Blue bar, 48 dp. "Next:" is the next page in the contents |
| Drawer with icon rail | Slides over a dimmed page. Rail: Home, Library, Contents, History, Search, Notes; Settings and Help at the bottom. Red bar marks the open section |
| Settings page | Back arrow; cards: Interface, Display graphics (inline or link), Open web links (in NexTM or system), Days to keep history, plus Text size and Print options |
| "..." sheet | Find on page, New note, Change configuration, Make a PDF, Active Configuration link, Settings, plus the NexTM features below |
| Tabs page | Grid of live thumbnails, X on each, Close All, +, Done |

### Features the reference does not show

| NexTM feature | Place in Touch mode |
|---|---|
| Control-marking banner | Directly under the top bar on every page and figure view (always); on every tab thumbnail; on every printout (unchanged) |
| Troubleshooting walk-through (answer, undo, show all steps) | Stays in the page itself, as now |
| Parts cart (open, edit, export) | "..." sheet: **Parts cart (n)**; also a cart button on parts pages as now |
| Spreadsheet export of a parts list | Button on the page as now; also in "..." sheet when the page has parts |
| Print to PDF (marking and watermark) | "..." sheet: **Make a PDF of this page**; Print options under Settings |
| PDF and video viewing | Open in the split or full-screen view like a figure; "Open in another app" is not possible on Android, so the existing "save a copy to Downloads" is used |
| Configurations | "..." sheet: **Change configuration** and the Active Configuration link |
| Notes import/export (Excel) | Notes panel: the Share button in the header |
| Manual's other files (PDFs, videos, graphics list) | Contents panel: a "Files" button at the top of the list |
| All-files-access prompt | Library and Add manual list, as now |
| Android Back key | Closes, in order: sheet, find bar, drawer, full-screen figure, split figure; then goes back a page |
| Search within a section, filters, work-package types | Search panel: the chips and "Look in" as now, laid out for touch |
| Long press where there is a right-click menu | Long press opens the same menus |
| User Manual, About, Release Notes | Help item on the rail (Help, User Manual, About, Release Notes) |

## 3. Stages (each ends with `cargo test` and a commit)

0. **Baseline.** Before changing anything: install the current APK, take Desktop-mode
   pictures of the practice manual on the tablet, keep them outside the repository.
1. **Interface switch and Touch shell.** Setting and saved choice; top bar, bottom
   bar, drawer with rail and the Contents, History, Search, Bookmarks and Notes panels;
   banner under the top bar.
2. **Home, Library, tabs, "..." sheet, find on page.** Tab thumbnails are taken by
   capturing the page area when you leave a tab (they keep the banner and are held in
   memory only, never saved to disk).
3. **Figure split and full screen.** Left half drawing with title, expand and close;
   right half text that scrolls; named callout highlighted; expand gives a full-screen
   figure with a Night Blue title bar and an X.
4. **Docs and release notes** (User Manual, Release Notes 1.1).
5. **APK, adb install -r, pictures of every screen beside its reference.**

## 5. Decisions (the person's answers, which replace the proposals in section 4)

* Work from the security fixes, merged first (merge commit 265157c); `touch-ui` branches from there.
* The public demo dataset (kept outside this repository); tablet and screen tests use it and the practice manual only.
* **Rotation is followed** (`orientation = "fullUser"` in the Android metadata; it was locked to landscape before). The layout adapts to the width: held upright, the drawing pane stacks above the text, the notes drawer stays on the right edge and is only as tall as its notes, and a drawing opened in its own window is sized to the picture. The owner reports it works on the tablet.
* **The callout is harmonised with the brand** in Touch: Service Blue, a third solid, with a 2.5-point Service Blue edge (`SPOT_CHOSEN_TOUCH`). Other hotspots keep their colours.
* **No change to fonts.**
* **No resizing for the keyboard.** The window keeps its size; Android's keyboard height is read (`android::keyboard_height`) and the find bar and dialogs are lifted above it.
* **No bookmarks.** Not on the rail, not in the sheet.

## 4. Questions asked before starting (my proposals are in bold; superseded by section 5 where they differ)

1. **Branch from where?** The security fixes are on `security/hardening` and are not
   merged. **Branch `touch-ui` from there, so the tablet gets both.**
2. **Where is the public demo dataset?** I need the IADS 4.0 demo `.iads` on this
   computer or the tablet to take matching pictures. Until then I use the practice
   manual only.
3. **Portrait and phone.** The pictures are landscape tablet only. **Until you give me
   portrait pictures (or tell me how IADS 5 behaves), Touch mode will be built and
   checked for landscape tablets.** (Settled in 1.3.2: the screen turns; held
   upright the drawing sits above the text and the notes drawer stays at the side.)
4. **Gestures.** The pictures show taps only. **I will add: tap the dimmed page to close
   the drawer, swipe the drawer closed, pinch and drag on drawings, long press for
   menus.** Tell me if IADS 5 has others (swipe between tabs, double-tap) that you want.
5. **Hotspots.** You said hotspot colours stay as they are, but the reference shows the
   named callout in green. **In Touch mode only, the chosen callout is green; the other
   hotspots keep their colours.**
6. **Type.** The brand sheet names Exo 2 (headlines) and Source Sans 3 (text). You asked
   for colour from the kit only. **Keep the present fonts**; embedding the brand fonts
   would add a few megabytes and is a separate step if you want it.
7. **Keyboard.** To stop the keyboard hiding the field, the Android manifest needs
   "adjust resize". **I will set it and test on the tablet; if it does not behave I will
   report it rather than work around it blindly.**
8. **Bookmarks** do not exist in NexTM today. **I will add them as described above.**
