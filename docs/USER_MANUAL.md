# NexTM User Manual

NexTM is a reader for technical manuals delivered as `.iads` files. It opens
the manual, shows its pages, drawings, PDFs and videos, and finds words in it
in a moment. This manual explains every part of the program, from the first
start to the keyboard shortcuts.

You can read it here, in the program, at any time: **Help → User Manual**.

## 1. Getting started

### Opening your first manual

1. Start NexTM. The **library** opens. It lists the manuals the program knows.
2. Choose **Add a manual…**, or drop one or more `.iads` files onto the window.
   (On a tablet or phone, see section 13.)
3. Click the manual's row (or its tile) to open it.

The first time a manual opens, NexTM reads it once and prepares a **search
index**. This takes a few seconds for a small manual and up to a minute or so
for a very large one, and a progress screen shows how far it has got. After
that the manual opens at once, and searching is immediate.

A made-up **practice manual** is in the library the first time you start the
program. Use it to try things out. You can remove it from the list whenever
you like; once removed it does not come back.

Your manual files are only ever read. NexTM never changes them.

### The library

The library lists every manual you have added, with its cover, weapon system,
ID, description, publication date and revision.

* The two buttons at the top right switch between a **list** and **tiles**.
* Click the **star** to mark a favourite.
* **Right-click** a manual for: Open, Open in a new tab, and Remove from this
  list. Removing a manual from the list does not delete the file.
* **Select Dataset** (File menu, Ctrl+D) brings the library back at any time.

## 2. The window at a glance

From top to bottom:

| Part | What it does |
|---|---|
| **Menu bar** | File, Edit, View and Help. Press Alt and the first letter of a menu to open it. |
| **Toolbar** | Back, Forward, then Table of contents, History, Notes, Search; Print; Help. At the right, the search box and, once you add parts, the cart. |
| **Tab strip** | One tab for every page you have open. |
| **Side panel** | The table of contents, history, notes or search results, one at a time. |
| **Page area** | The page you are reading, with its title bar, and the drawing pane beside it when one is open. |
| **Status line** | The manual's name and number, and **Active Configuration** (see section 7). |

Buttons in a page's title bar, at the right, depend on the page: print or save
as a PDF, save a parts list as a spreadsheet, show this page in the table of
contents, display figures in line, add a note, list all files of the package,
and save a copy of the file.

On Windows, saving uses the usual Save box. On Linux and Android, NexTM saves into
your **Downloads** folder, never over a file that is already there (it adds a number
to the name instead), and says where the file went.

### Tabs

Click a link normally and the page opens in the current tab. To keep your
place and open it in another tab, **Ctrl+click** the link, **middle-click** it,
or right-click it and choose **Open in a new tab**. **Ctrl+T** opens a new
tab and **Ctrl+W** closes the current one. The small arrows at the right of the
tab strip step through the tabs, and the list button lists them all.

### Back and Forward

**Back** and **Forward** (or Alt+Left and Alt+Right) step through the pages you
have visited, like a web browser. **Alt+Up** and **Alt+Down** go to the
previous and next page in the manual's order.

## 3. Reading a page

### The table of contents

Open it with the first toolbar button (or Ctrl+Shift+T). Folders open and close
with the arrows. The current page is marked. **Previous** and **Next** step
through the manual in reading order, **Collapse all** closes every folder, and
the ring button in a page's title bar finds the page in the tree.

Right-click an entry to open it in a new tab or to search only that section.

### Links

Blue text is a link. A link may go to:

* another page of the manual, or a particular line of it (the line lights up
  for a moment, with a marker beside it);
* a figure, or one sheet of a figure;
* another manual in your library (it opens, and takes you to the place);
* a PDF, picture or other file inside the manual;
* a web address (it opens in your web browser).

Links are underlined, and a link you have followed turns purple. Rest the
pointer on a link or picture to see where it is, written like
`package:///folder/file`. Rest it on an abbreviation or other defined term (or
press and hold on a touch screen) to read what it stands for; a click still
goes to its glossary entry. **Edit → User Settings → Links as in the original**
turns the underline and the purple off.

### Change bars

When a manual's current change altered a paragraph, a table or a step, a black
bar stands in the margin beside it. Rest the pointer on the bar (or press and
hold) to read the change number and the comment that goes with it. Changes made
by earlier issues of the manual show no bar. Printed pages carry the same bars,
with "Change n" at the foot of the sheet.

### Lists of figures and tables

The **Figures and tables** button under the contents buttons (also **View →
Lists of Figures and Tables**) opens a list of every numbered figure of the
manual, and a second list of its tables. Choose an entry to go to it.

### Long tables

When you scroll past the top of a long table, its heading rows stay at the top
of the window until you reach the end of the table.

### Restore Initial View

**View → Restore Initial View** puts the side panels, their widths, the drawing
pane and the drawing's zoom back as they were at the start. The page you are
reading and your tabs stay as they are.

### Figures and drawings

A click on a figure link, an item number, or a picture in the text opens the
**drawing pane** beside the text. The pane stays closed when a page opens and
while you scroll, so it never appears unasked. It keeps the drawing it shows
until you pick another.

In the drawing pane:

* **+** and **−**, the mouse wheel, or a pinch zoom in and out; **0** or a
  double-click fits the drawing.
* Drag to move the drawing (hand tool), or drag a box to zoom into it (box tool).
  The tool buttons are at the top of the pane.
* **R** turns the drawing a quarter turn.
* **‹ Sheet 17 of 30 ›** moves between the sheets of a figure. Sheets carry the
  numbers the manual gives them, so a link to "Sheet 17" shows sheet 17, even
  where the manual also has sheets such as 4.1 in between.
* **Green boxes** on a drawing are clickable. They lead to another drawing,
  another page, or the parts entry for that item. Orange means the pointer is
  on one; blue marks the one you asked for.
* An item number that ends in **+** in a parts list is drawn on more than one
  sheet. Click it to choose the sheet.

Under **View** or in the title bar, **Display in-line figures** draws the
pictures inside the text instead of beside it.

To open a drawing in a window of its own, **right-click** it (or a link to it)
and choose **Open in a new pop-out window**. The window has its own zoom and
sheet buttons.

### The right-click menu

Right-click a link or a picture, in the text or in the pane, to choose:

* **Open in the side pane**,
* **Open in a new pop-out window** (pictures),
* **Open in a new tab** (the link opens exactly as a plain click would),
* **Properties…** (name, type, sizes, the path inside the manual, and whether
  the file reads and draws; useful when a picture will not show).

### Notes in the margin

A page that carries a note shows it in a tray at the side. **>>** closes the
tray and the tray button in the title bar brings it back.

### Find on this page

**Ctrl+F** opens the find bar. Everything you type is marked on the page, even
part of a word. The match you are on is orange. **F3** or **Enter** goes to the
next match, **Shift+F3** to the previous one, and **Esc** closes the bar.

### Warnings, cautions and notes

Warnings and cautions have a red or yellow striped frame with their icons; notes
have a plain frame. They are always shown in full.

### Troubleshooting pages

A troubleshooting page leads you through step by step.

* Answer a question by pressing its button (or typing, where it asks for a
  reading). The next step appears.
* **UNDO** takes an answer back.
* **Show all steps** writes the whole page out at once. Each answer then says
  which step it leads to. **Guide me step by step** goes back.
* **Start over** clears your answers.
* Searching for a word on the page shows every step.
* Your answers are kept until you close NexTM.

NexTM cannot run **automated diagnostics**, which need test equipment connected
to the vehicle. Where a test offers both, use **Manual Diagnostics**.

### Parts lists, the cart and spreadsheets

In a parts list:

* the **up arrow** opens the next higher assembly;
* the **down arrow** opens the part's own breakdown;
* the **cart button** adds the part to your parts cart.

When the cart has something in it, a cart button with a count appears at the
right of the toolbar. Click it to change quantities, remove lines, clear the
cart, or export it as an Excel file.

The green **spreadsheet button** in a parts page's title bar saves that work
package's parts list as an Excel file named after the work package.

### Maintenance allocation charts

A maintenance allocation chart (MAC) is shown as a ruled table: group number,
component, function, the hours for crew, maintainer, below depot and depot, the
tools needed, and remark codes. The lists of tools and test equipment and of
remarks follow it.

### PDFs and videos

A link to a **PDF** inside the manual opens it beside the text (Ctrl+click
opens it in a new tab). **Open in external viewer** hands a copy to your PDF
program. A **video** (`.mp4`) plays in the pane with its own controls.

The **folder button** in a page's title bar, or in the contents panel, lists
every file of the package: PDFs, videos, drawings and the rest.

## 4. Printing and saving pages

The red **PDF** button in a page's title bar (also the printer button, Ctrl+P,
and **File → Print**) makes a PDF of the page and opens it in your PDF program,
where you print it. The page's control marking (for example CUI) and the
manual's watermark are on every sheet. A page with very many drawings takes a
few seconds to make.

Each sheet shows the work package number, the date and time it was printed,
"Printed copy: destroy after use", and, after the last block, "End of work
package".

**File → Print Screen** makes a one-sheet PDF of what the window shows, with the
control marking.

**File → Print Options** sets the paper size (Letter, Legal or Tabloid) and
whether the page is upright or sideways.

The PDF is a temporary copy. It is removed the next time NexTM starts.

## 5. Searching

Type in the box at the top right of the window, or open the **Search** panel
(Ctrl+Shift+F). Results appear as you type, best match first, with a short
preview of each match.

### How words are matched

* Capital letters do not matter.
* A word of one to three letters matches only whole words ("hub" finds "hub"
  but not "hubcap"); longer words also match inside words.
* **All words** (the usual choice) finds pages that contain every word you
  typed. **Any word** finds pages that contain at least one of them. **Phrase**
  finds the words together, in order. Putting words in "quotes" also searches
  for a phrase.

### Narrowing a search

You can narrow a search *before* you run it, so it only looks where you want:

* **Chips** under the box limit the search to a kind of work package (general
  information, operator instructions, troubleshooting, PMCS, maintenance,
  parts, ammunition, supporting information, other).
* **Look in** limits it to the whole manual, to the section you picked in the
  table of contents (right-click a contents entry and choose to search it), or
  to all your manuals.
* **More filters** limits by maintenance level and by the kind of text:
  titles, headings, body text, warnings, cautions, notes, tables, parts data,
  figure titles, and the words inside drawings.
* The configuration you chose (section 7) also applies: text that does not
  belong to your equipment is not searched.

Narrowing makes the search faster as well as more precise. The counts on the
chips show how many pages match in each kind.

Click a result to open its page, with the words marked. Right-click it, or
Ctrl+click, to open it in a new tab.

## 6. History

The **History** panel (Ctrl+Shift+H) lists the pages you have visited, grouped
by day (Today, Last Week and so on). Click one to go back to it, even in a
manual you have closed. **Clear History** empties the list. Under **Edit →
User Settings** you choose how many days history is kept (the usual is 30).

## 7. Configurations

Many manuals cover several vehicles or equipment versions, and some text applies
only to one of them. **Active Configuration**, at the right of the status line
(or **File → Select Configuration**), lets you choose yours. Text that does not
apply to it is hidden, including in searches.

* Choose a group's option with its round button (one choice) or tick box (several).
* A choice can open further choices below it. For example, choosing the
  vehicle platform (2.5 ton, 5 ton, 10 ton) shows the models and the
  transmission for that platform.
* Click a round button again to take it off. A group you leave unanswered means
  "any of these": its text stays visible.
* **Clear choices** takes every choice off but keeps the box open, so you can
  start again. **Apply** keeps your choice. **Show All** clears it and applies
  that at once, so every page shows everything. **Cancel** leaves things as they
  were.

The choice is remembered for each manual.

## 8. Notes

You can attach your own notes to pages.

1. Open a page and press the note button in its title bar (**Add a note to this
   page**).
2. Write the note's text, and pick or type a **category** (optional). The note
   is filed under the title of the page.
3. The note appears in the **Notes** panel (Ctrl+Shift+N), grouped by category.
   Click a note to go to its page.

The share button in the Notes panel **exports** the notes of the open manual (all
of them, or one category) as an Excel file, and **imports** notes from an Excel
file. The columns are the same as the original reader's, so notes can be passed
between the two. Importing twice does not duplicate notes.

Set the name that goes on your notes under **Edit → User Settings**.

## 9. Settings

**Edit → User Settings** has:

* **Name on your notes.**
* **Keep history for** a number of days.
* **Document Font Size** and **Application Font Size**: five sizes each, from
  Very Small to Very Large. Ctrl and + or − change the document size, and
  Ctrl+0 returns to the usual one.
* **Display in-line figures.**
* **Links as in the original**: no underline and no purple for followed links.
* **Interface**: Touch or Desktop (see "Choosing between Touch and Desktop" in
  section 13). The same choice is under **View → Interface**.

**Help → Release Notes** lists what changed in each version, newest first.

**View** switches between a normal window and **Full Screen** (F11), and opens
each side panel.

**Edit → Configure Workspace** chooses where NexTM keeps your history, notes,
search indexes and settings: for the current user (the usual) or for all users
of the computer. If the folder already holds NexTM's files, they are used;
otherwise NexTM starts fresh there.

## 10. Keyboard

Everything can be done from the keyboard. Press **F1** in the program for the
list.

| To | Press |
|---|---|
| Move to the next or previous control | Tab, Shift+Tab |
| Press the focused control | Enter |
| Close a menu or step back | Esc |
| Move between parts of the window | F6 |
| Scroll | Arrow keys, Page Up, Page Down, Space, Shift+Space, Home, End |
| Menus | F10, or Alt and F, E, V, H |
| Open a file / the library | Ctrl+O / Ctrl+D |
| Contents, History, Search, Notes | Ctrl+Shift+T, H, F, N |
| Find on this page; next; previous | Ctrl+F; F3; Shift+F3 |
| New tab, close tab, switch tab | Ctrl+T, Ctrl+W, Ctrl+Tab and Ctrl+Shift+Tab |
| Back, Forward | Alt+Left, Alt+Right |
| Previous page, next page | Alt+Up, Alt+Down |
| Print | Ctrl+P |
| Bigger, smaller, usual text | Ctrl+plus, Ctrl+minus, Ctrl+0 |
| Full screen | F11 |
| Drawings: zoom, fit, turn, move | + and −, 0, R, arrow keys |
| Drawings: next or previous sheet | Page Down, Page Up |
| In the contents: choose, open, close | Up and Down, Right, Left |
| In the contents: show page, open in a new tab | Enter, Ctrl+Enter |
| In the contents: search this section | Shift+F10 |

## 11. Where your data is kept

* Your manuals stay where they are. They are only read.
* History, notes, favourites, the library list, settings and search indexes are
  kept in your user folder: `%APPDATA%\NexTM` on Windows, `~/.local/share/nextm`
  on Linux, and the program's own folder on Android. Search indexes can be
  rebuilt at any time.
* Temporary PDFs and file copies are kept in the system temporary folder and
  removed when NexTM next starts.
* NexTM does not send anything anywhere. It has no accounts and uses no network,
  except when you click a web address in a manual and your browser opens it.

Technical manuals are often controlled information. Handle the files, and any
copy, export or print of their content, as the manual's own distribution
statement requires.

## 12. Hints and fixes

**A picture shows "NexTM could not draw this picture".** Right-click it and
choose **Properties…**. It tells you the file's type and size, and whether the
file reads and draws. Some very old picture formats are not drawn.

**A search seems to find too much.** Narrow it before you run it: choose a chip,
a section under **Look in**, or a kind of text under **More filters**.

**A page shows less than the printed manual.** Check **Active Configuration**
at the bottom right. If it is not **Show All**, text for other equipment is
hidden. Press **Show All** to see everything.

**The first opening is slow.** The search index is being prepared. It happens
once for each manual.

**A manual was moved.** Add it again with **Add a manual…**. Your notes and
history are matched to the manual by its identity, not by where the file is.

**A troubleshooting page asks for a reading.** Type the value and press Enter;
the next step appears.

## 13. Tablets and phones (Android)

NexTM for Android is the same program. It starts in the **Touch** interface,
described below. The screen turns with the device. Sideways (landscape) is the
layout it was made for; held upright (portrait) the same layout is used on the
narrower screen, with the picture above the text, and the notes drawer still
comes in from the right edge. A picture opened in its own window is sized to the
picture. To keep the screen from turning, lock rotation in Android's quick settings.

* **Installing.** Copy `NexTM-android-arm64.apk` to the device and open it, or
  install it from a computer with `adb install -r NexTM-android-arm64.apk`.
  Android asks to allow installing from this source.
* **Adding manuals.** Copy your `.iads` files to the device (Downloads is the
  easiest place), then use **Add a manual…**. NexTM's file list opens at
  Downloads and has buttons for Internal storage, Documents and any memory
  card. Tick **Show all files** if you do not see a file.
* **Allowing access to files.** If the list says Android is not letting NexTM
  see the files, press **Allow access to files**. On Android 11 and newer this
  opens the settings page "All files access": switch it on for NexTM and come
  back. On Android 10 and older a permission box appears instead.
* **Touch.** Tap to click and press and hold for the right-click menu. On a
  drawing, drag with one finger to move it and pinch to zoom (double-tap puts it
  back); the "drag a box to zoom" mode of the Desktop interface is not used
  here. On a page, drag with one finger to scroll and pinch to change the text
  size. Dragging never lights up text. To copy words, press and hold on them:
  the menu that opens works on the word under your finger (**Copy "word"**,
  **Copy this paragraph**, **Select text…**, **Search the manual for "word"**)
  and, on a link or a picture, keeps the choices it always had (side pane, pop-out
  window, new tab, properties); it also offers **Find "word" on this page** and
  **Add a note to this page…**. **Select text…**
  shows the paragraph in a box where you drag across the words you want and
  press **Copy selection**. Android's own word-selection handles are not
  available in NexTM yet.

### The Touch interface

The Touch interface is laid out for a finger: everything you tap is at least
a finger wide, and the page has the whole width of the screen.

* **Top bar.** The menu button (three lines) opens the drawer. Next to it are the
  title of the page and its work package number. At the right are the **Search**
  field, which opens the search in the drawer, and the **Tabs** button, which
  shows how many tabs are open.
* **Notes on the page.** A yellow tab sits at the right edge of the page, over its
  margin, and shows how many notes the page has, or **+** when it has none. Tap it,
  or drag it across the page, to pull out the drawer of this page's notes. The
  drawer is only as tall as its notes and the **Add note** button need, and lies
  over the text: tap a note to edit it, **Add note** makes a new one. Tap the
  page beside it, press the close button or press Back to put the drawer away. The
  notes of the whole manual are still under **Notes** in the main drawer.
* **Table of contents.** A heading too long for the drawer ends in "…". Drag it
  sideways with a finger to slide the text and read the rest; dragging up or
  down still scrolls the list, a tap opens the page and a press-and-hold gives
  the same menu as a right-click. A row takes a shade while a finger rests on it.
* **Page.** Directly under the top bar. A control marking such as CUI always stays
  at the top of a page.
* **Bottom bar.** **Back** and **Forward** (dimmed when there is nowhere to go),
  **Next: …** in the middle, which goes to the next page in the contents, and the
  **…** button, which opens the sheet.
* **The drawer.** A strip of buttons on the left and a panel beside it. From the
  top: **Home**, **Library**, **Table of Contents**, **History**, **Search**,
  **Notes**; at the bottom **Help** and **Settings**. The red marker shows the
  open section. Tap the dimmed page, swipe the drawer to the left, or press Back
  to close it. Choosing a page closes it. In **Notes**, the red **+** makes a new
  note and the share button imports or exports notes.
* **The sheet** (the **…** button). **Find on page**, **Create a new note**,
  **Change current configuration**, **Make a PDF of this page**, and the
  **Active Configuration** link. Under them: **Parts cart** (once something is in
  it), **Parts list (spreadsheet)** on a page that has parts, **All files in this
  package**, **Print options**, **Print screen** and **Restore initial view**.
  **Settings** is at the bottom right. Drag the
  sheet down or tap outside it to close it.
* **Find on page.** The bar sits along the bottom: **Close**, the words, how many
  matches, and up and down arrows. The matches are marked in the text. The
  keyboard comes up over the bottom of the screen; the window is not resized, and
  the bar is lifted above the keyboard.
* **Tabs.** Tap the Tabs button for a card for each tab, with a picture of its
  page (including its control marking). The current tab has a blue frame. Tap a
  card to go there, the **×** to close it. **Close All**, the red **+** (new tab)
  and **Done** are at the bottom. The pictures are kept only while NexTM runs and
  are never saved.
* **Figures.** Tapping a figure link puts the drawing on the left half of the
  screen, with its title, an **expand** button and a **×**, and the text on the
  right half, which scrolls on its own. The callout you asked for is outlined in
  blue on the drawing. **Expand** gives the drawing the whole page; its **×** goes
  back to the halves, and the next **×** puts the drawing away.
* **Home** has a note about NexTM (which you can put away), **Browse…** to add a
  manual, your library and your recent pages. **Library** is a card for every
  manual, and the red **+** adds one; press and hold a card for the menu.
* **Settings** is a full page: **Interface** (Touch or Desktop), how figures are
  shown, page text size, the size of buttons and lists, how long history is kept,
  and buttons for your name on notes, print options and this manual.
* **Back.** The Back key closes, in turn, the sheet, the drawer, the find bar, a
  full-screen drawing, the drawing beside the text, and last goes back a page.

### Choosing between Touch and Desktop

**Settings → Interface** (or **View → Interface** and **Edit → User Settings** in
the Desktop interface) switches at once. Nothing is lost: the open manual, tabs,
pages, history, search and cart stay as they are. NexTM remembers the choice.
The Desktop interface is the same as on Windows; it is small for a finger but
has the menus and keyboard shortcuts.

Windows and Linux offer the same switch. They start in the Desktop interface; pick
**View → Interface → Touch** (or **Edit → User Settings**) to try the Touch interface,
for example on a touch-screen laptop, and the choice is remembered.

## 14. What NexTM does not do

* It does not run automated diagnostics that need test equipment on the vehicle.
* It does not change, repair or re-save your manual files.
* A few very old or rare drawing formats are not drawn; Properties tells you
  which file is the problem.
* The Linux version builds, passes its tests and starts (checked on 1.1.0) but has
  had little hands-on use. Android has been tested thoroughly on one tablet, not on
  other devices. The Touch interface is laid out for a tablet; held upright it
  stacks the drawing above the text, and a phone has had little testing.
* It has no deficiency or improvement reporting (including DA Form 2028) and no
  automated logistics (parts requisitions, fault status reporting, supply
  links). The parts cart and Excel export work as they always have.
* NexTM follows the 40051E viewer functionality and display rules for the
  features listed in the Release Notes, with those exceptions. It is not an
  authorised or compliant viewer: IADS remains the only authorised Army viewer.
* Content a manual marks as deleted is not yet hidden or flagged.

## 15. Licence, name and icon

NexTM is copyright © 2026 Nathan Fenton and is released under the MIT License. You
can read it in the program under **Help → License** (in the Touch interface, the
drawer's **Help** list); it is also the `LICENSE` file of the project. **Help →
About NexTM** shows who holds the rights.

The licence covers the program's code. The name **NexTM** and its icon belong to
Nathan Fenton, who reserves all rights in them. The icon is the kanji 捷 (*shō*),
slanted forward for speed and read as *nimble*, *quick* and *victory*; the drawing
of the character with two lines swept beneath it, and its colour scheme, are the
mark. If you share a changed version of the program, give it another name and icon.
Your manuals are not part of NexTM and keep their own distribution rules.
