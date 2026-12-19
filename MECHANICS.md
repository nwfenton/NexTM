# How the original reader works, and what NexTM does

## How this was read

`IADS4.exe` is a .NET program. Its only native function is the start-up stub at
`0x879862`, which jumps to the .NET runtime (`_CorExeMain`), so the native
decompiler has nothing else to show. The rules live in the .NET instructions of
the program and its libraries, which were read directly. (The C# decompiler,
ILSpy, is not installed.) Each address below is the method's RVA in the named
file, with its metadata token. NexTM's code is written from this sheet.

## Package format (`.iads`)

| Rule | Where |
|---|---|
| Optional two-byte `PK` marker, then an XML `<Package>` manifest up to the first zero byte | Packaging `Package::.ctor`, RVA 0x2220, 0x0600000c |
| Files follow, gzip-compressed, back to back in manifest order | Packaging `Compressor::Decompress`, RVA 0x2180, 0x0600000a |
| Five extra zero bytes at the end are allowed (a "locked" package) | Packaging `Package::ValidatePackage`, RVA 0x30E4, 0x06000034 |
| Paths ignore case and treat `\` as `/` | Packaging `Tools::NormalizeFilepath`, RVA 0x41F8, 0x0600004c |

## Work-package numbers

Lookups `AssignSequenceNumbersAsync`, RVA 34372, 0x06000110: `WP {0:0000}` in
table-of-contents order, counting every place an entry appears. A number stated
in the file (`wpseq`) is used as it is and does not move the count; a package
added by a change (`insertwp` with `chngno`) reads `WP 0000.1`; an entry may
restart the count. NexTM does not write the 38784 (`WP 0000 00`) form.

## Names in the contents list

| Rule | Where |
|---|---|
| An entry shows the title the list gives it, else the page's own title | Legacy Navigation `LegacyTableOfContents::SetTocEntryTitleAsync`, RVA 9708, 0x0600001f |
| The page's own title depends on its kind: fixed names for front matter and some kinds, "Level + name" for manual divisions, the names on a title page, the manual numbers on a cover, otherwise the first title | Legacy Documents `_40051Document::GetDocumentTitle`, RVA 12300, 0x0600003f; the embedded title map |
| Older (38784) pages: `prtitle`, `nomen` or `title`, with the publication type and number in front | `_38784Document::GetDocumentTitle`, RVA 9004, 0x06000012 |
| A footnote or effectivity reference in a title reads as the code, e.g. "(AP)" | Legacy Documents `AMCOMDocument::GeneralizeReferencesInText`, RVA 27480, 0x06000071; the `ftnref` page template |

## Search

| Rule | Where |
|---|---|
| Quotes make a phrase | Search `MatchEvaluator::.ctor`, RVA 0x3978, 0x060000ab |
| Whole-term match: the full text as whole words, any space between them, any case | Search `GenerateFullMatchRegex`, RVA 0x3A00, 0x060000b0 |
| Other matches: any one word; words under 4 characters must be whole words | Search `GeneratePartialMatchRegex`, RVA 0x3A3C, 0x060000b1 |
| A word inside a whole-term match is not counted again | Search `TryGetMatches`, RVA 0x3B48, 0x060000b3 |
| A preview is 15 words before and 15 after | Search `GetResultsFromMatches`, RVA 0x3C84, 0x060000b4 |
| Up to 10 different previews per page, whole-term ones first | Search `SearchResultSummaryFactory::Create`, RVA 0x672C, 0x06000175 |
| **Score = whole-term matches × 10000 + other matches**, highest first | IADS4.exe `SearchResultWrapper::.ctor`, RVA 0xD78C, 0x0600037d |
| Recent searches: per manual, newest first, repeats merged ignoring case, no limit | Search `AddRecentSearch`, RVA 0x446C; `GetRecentSearches`, RVA 0x4528 |
| Typing only offers suggestions; the search runs on Enter | IADS4.exe `SearchViewModel::set_SearchText`, RVA 0x28CC5, 0x06000d51 |

Why it is slow: `SearchExecutor::ResolveContentAsync` (RVA 0x5324) works out the
content and links of every file again for each search.

A list of ignored "stop words" has a method (`FilterStopTokens`) that nothing in
the Search library calls, so no words are ignored.

NexTM follows the rules above. Deliberate differences:

* Reads every page once and keeps the plain text in memory, so a search takes
  milliseconds.
* Searches as you type.
* Starts in **all words** mode; the original's "any word" is one click away.
* Limits by manual, section, work package, type, maintenance level, kind of text
  and configuration, applied before ranking.
* Shows 3 previews per result until asked for the rest (up to 10).
* Also searches words written inside CGM and SVG drawings.

## Side panel

| Rule | Where |
|---|---|
| Pinned by default | Settings `DisplaySettings::get_PinGuidepost`, RVA 0x36AF, 0x060000a8 |
| Unpinning switches the panel to a second, hidden-away state | IADS4.exe `ApplicationViewModel::UpdateGuidepostPin`, RVA 0x1C761, 0x0600090d |

NexTM is simpler here: an unpinned panel closes once you open a page from it.

## Pages

| Rule | Where |
|---|---|
| The drawing pane stays closed until a click asks for something in it (a figure link, item number, picture, or a link to a picture or PDF); scrolling never opens it or changes it. A click on a picture opens the pane, not a window; a window is a right-click choice | The person's instruction. The original's own opening rule was **estimated** from its pictures (looked in IADS4.exe `DocumentViewModel` scroll and graphics handlers, RVA 0x20F80, 0x203A0, and the page scripts; neither showed it) and is no longer followed |
| Right-click on a link or picture offers: side pane, pop-out window (pictures), new tab (the link followed as a Ctrl-click does), Properties. Hovering shows `package:///` and the path | The person's instruction, not measured in the original |
| A link to a figure or a sheet id of one, in this package or another, shows that sheet in the pane and lights the figure's line | The person's instruction |
| A sheet is called by the number its `sheet` attribute gives it ("17", "4.1") and "of" its `totalsheets` value, never by its place in the list (a drawing with sheets 2.1, 4.1 and so on has more drawings than numbers) | The person's instruction, from a link to "Sheet 17" that read "Sheet 29"; the attributes are in the a large package |
| `&name;` written in the text, where the page declares `name` as an included file, reads as that file's content (warning text is kept this way in a vehicle package); a name used only in an attribute stays a picture name | Read from a vehicle package (about 90 warning files); not in the original's measured values |
| A choice with no applicability of its own, that only holds other choices (the vehicle platform), is remembered under a name of its own beginning with "@", which no page carries | Read from a vehicle package's dataset; not in the original's measured values |
| An applicability range that holds nothing keeps its closing tag below its opening tag | Seen in a vehicle package |
| A maintenance allocation chart (`mac`) is a ruled table: group number, component, function (named from `maintfunc/@func`), the crew, maintainer, below-depot and depot hours (`c`, `f`, `h`, `d`), tool codes and remark codes, with the two lists that follow it (`tereqtab`, `remarktab`); a code in a row is the text of the element it refers to | Read from the a large package's chart style sheet (column order and headings); not in the original's measured values |
| On Android the file list shows a notice and a button to the system's "All files access" page until access is allowed, and looks again every second | The person's instruction; the permission names are Android's |
| Every picture is tried, whatever size the contents list gives it (some packages list every size as 0); what cannot be drawn says only "NexTM could not draw this ... picture", and nothing is said about the author's file | The person's instruction |
| `.wmf`, `.emf` and `.pic` figures are drawn (a `.pic` is either a settings file naming a picture, or XML laying numbers and arrows over one); the `.pic` hot areas and button icons are not yet | Read from a large package (5,300 `.pic`, 2,100 `.wmf`, 15 `.emf`); not in the original's measured values |
| A page whose own metadata (`wp.metadata/applicability`) names a configuration shows that banner at the top | Legacy Documents `_40051CDocument::GetFileApplicabilityString`, RVA 0x2C98, 0x06000033 |

## How the contents tree is built

| Rule | Where |
|---|---|
| The tree is the dataset's contents file (`TocFilepath`): one row per `tocEntry`, nested and ordered exactly as written. Nothing is sorted or moved to another book | Legacy Navigation `LegacyTableOfContents::LoadAsync`, RVA 14804, 0x060000a8 |
| Entries added from inside a page go **ahead of** the entries the file lists under it | `SetAutogeneratedChildrenAsync`, RVA 17884, 0x060000ae |
| No entries are added at all for one particular dataset the original singles out by id (here its id is kept only as a 64-bit FNV-1a hash, `0xf6220e9ce19e6f3e`) | same function |
| At first every entry is shut; a tree with a single top entry opens it | IADS4.exe `TableOfContentsViewModel` `Load`, method `<<Load>b__0>d::MoveNext`, RVA 383060, 0x0600165e |

Checked on the 30 October 2026 package: NexTM's 35,122 rows have the same
depth, title and file as the contents file read with the Windows XML reader.

## Fold-outs under a page in the contents

| Rule | Where |
|---|---|
| Description pages: each `eqpinfo` and `locdesc` (their own title, else the standard one) with titled `eqpdesc` / component tables beneath; then Equipment Differences, Data and Configuration | Legacy Documents `_40051Document::GetSubLevelTocEntries`, RVA 0x488C, 0x06000052 |
| Theory pages: titled system and subsystem theory; controls pages and operational checks: only when more than one entry; all other pages: none | same function |
| A title that differs from the standard one reads "Standard - Title" | `_40051Document::GetTocEntryTitle`, RVA 0x4E78, 0x06000054 |

## Work-package layout

| Rule | Where |
|---|---|
| The top line is who it is for plus the kind of work: `maintainer` on a maintenance page reads "MAINTAINER MAINTENANCE"; instruction, troubleshooting kinds end in their own word | Legacy Documents `_40051Document::PreprocessMaintlvl`, RVA 14856, 0x06000045 |
| Paragraphs are numbered "1.", "a.", "(1)", "(a)", "1"; a `label` replaces the number and `nonum` removes it | embedded paragraph-numbering style sheet |
| An untitled main paragraph shares its line with the first heading under it | the pictures of the original |
| Setup items are indented a little with no gaps; a quantity reads "(2)"; a reference to a whole work package also gives its title | embedded setup-item style sheet; the pictures |
| A reference to a table or drawing kept as its own page reads as that page's title, a drawing adding "(Figure N)"; one to a sheet adds ", Sheet N" | the pictures of the original |
| Pages marked `security="cui"` carry a purple "CUI" band; a manual's watermark lies pale across the page | the pictures of the original |
| A file that is only a table is a full ruled table, numbered by its `label` | seen in a large manual; the pictures |
| Column headings are bold and centred; a heading over two rows sits on the lower one | the pictures of the original |

The notes tray beside a page opens and closes with the ">>" button on it or a
button in the page's title bar; both exist only when the page has a note.

## History

| Rule | Where |
|---|---|
| Headings: Today, Yesterday, weekday names since Sunday, Last Week, Older | Core `HistoryItem::get_Age`, RVA 0x3ACC, 0x060000c6 |
| Weeks start on Sunday | Core `HistoryItem::.cctor`, RVA 0x3978, 0x060000b9 |
| A page appears once per day; visiting again updates its time | Core `HistoryManager::AddHistory`, RVA 0x3854, 0x060000b4 |
| Kept 30 days by default (changeable) | Settings `get_DaysToKeepHistory`, RVA 0x3443, 0x06000093 |

## Library

Favorites first (IADS4.exe `DatasetManagerViewModel::.ctor`, RVA 0x21620), then
by manual ID (Settings `get_DatasetSortMemberPath`, RVA 0x2B0B, default `Id`).

## Page text and drawings

| Rule | Where |
|---|---|
| Five text sizes: 70, 85, 100, 130, 170 %; starts at 100 % | IADS4.exe `ConvertFontSizeToZoom`, RVA 0x31650, 0x06001040; Settings `get_DocumentFontSize`, RVA 0x36E9 |
| Page text is 15 px | `40051C` style sheet in `IADS.Legacy.RenderingAssets.Embedded.dll` |
| Drawing zoom stays between 100 % and 619.17 % (1.2¹⁰) | IADS4.exe `MediaViewModel::set_Zoom`, RVA 0x279E8, 0x06000cf4 |
| Ctrl +/− on a drawing steps 100 points | IADS4.exe `IADSBrowser::UserControl_KeyDown`, RVA 0x32A44, 0x060010c6 |
| A zoom box must be over 10 px each way | IADS4.exe `MediaView::setZoomBoxSize`, RVA 0xABA4, 0x060002a3 |
| Figures sit beside the text unless in-line display is switched on (off at first) | Settings `get_FiguresDisplayInline`, RVA 0x352C |
| The "display in-line figures" button on a page switches that setting | IADS4.exe `DocumentViewModel::toggleInlineGraphicsCommand_ExecutedAsync`, RVA 126692 |
| That button shows on pages that have figures, except lubrication charts (`lubewp`, `lubetypeswp`) | Legacy Documents `Document::get_SupportsInlineGraphics`, RVA 44796 |
| A drawing stored as its own page (root element `figure`) is a figure like any other | seen in a large manual |
| Many `.svg` drawings only wrap a `.png` or `.g4` picture and add click areas; the picture is shown | seen in a large manual |
| Click areas in a drawing file (`iads_hotspot`) are lime, orange under the pointer, blue when selected, 0.3 solid; named regions (`iads_region`) show only when pointed to | RenderingAssets.Embedded graphic style sheet; the manual's own `styles.css` |
| A click area leads to a page, a line of a page, another drawing, or a place on one; some may open a menu of choices | the manual's own `script.js`; IADS4.exe `CefRequestHandlerForCustomContent::OnBeforeBrowse`, RVA 211420 |
| Item numbers of a parts list are boxed on the drawing and clicking one goes to its entry | IADS4.exe `DocumentViewModel::GetHotspots`, RVA 128744 |
| So are callouts in parts items and table rows tied to a figure (`assocfig`) | StandardSupport `FigureSupport::GetHotspots`, RVA 63172 |
| A number matches alone or in a list ("4, 5, 6"); the box is the words plus 20 % of their width and 10 % of their height each side | RenderingAssets.Embedded `HotspotModule` (`AddHotspot`, `setRectSize`) |
| A callout in running text reads "(Figure N, Item L)" and lights that item on the drawing | the manual's `common-templ-v6_0.xsl`; `HotspotModule` `SelectHotspot` |
| Drawing buttons: Reset, Zoom in (+100 points), Zoom out (−100), Zoom mode, Drag/Pan mode, Open in external viewer, Full screen | IADS4.exe `MediaView` screen layout and its zoom commands |

Deliberate differences, as asked for: each press of a zoom button changes the
size by a fifth instead of 100 points; the circular-arrow button turns the
drawing (in the original it resets it); the frame button opens the figure in
its own window. Mouse-wheel zoom is ours. The original opens PDFs in another
program by default (`get_OpenPdfsExternally`, RVA 0x34F2); NexTM shows them
itself.

## Menus

Read from the main window's compiled screen layout in IADS4.exe.

* **File:** Open (Ctrl+O), Recent, Select Dataset (Ctrl+D), Select
  Configuration, Print (Ctrl+P), Print Options, Exit.
* **Edit:** Copy, User Settings, Configure Workspace (this user, or all users).
* **View:** Normal, Full Screen (F11), Table of Contents, History, Search
  (Ctrl+Shift+F), Notes, Document Font Size, Application Font Size (Very Small
  to Very Large).
* **Help:** Show Help, About, Release Notes.

Left out on purpose: bookmarks (notes cover them), the Army change-request form
(NexTM cannot send one, so it does not offer it), and the original's authoring
and logging entries. Paper sizes under Print Options are Letter, Legal and
Tabloid (IADS4.exe `PrintSettingsDialogViewModel::.ctor`, RVA 83016). The
workspace is the folder the program saves in; the original keeps its location in
the registry, NexTM in a small `workspace.txt`.

The original's control list (`capture/ui-tree.json`) names a fifth menu,
**Author**, but gives it no place on screen: it is hidden, **Help** follows
**View** directly, and the pictures show four menus. NexTM shows the same four.

## Configuration (what gets hidden)

| Rule | Where |
|---|---|
| "Show All" shows everything; otherwise a tag counts if it is selected | Applicability `LiteralAssertion::Evaluate`, RVA 0x23DC, 0x06000020 |
| Several tags on one element: any of them | StandardSupport `GenerateConstraint`, RVA 0x10D10, 0x06000218 |
| Tagged text inside tagged text: both must hold | StandardSupport `GetApplicability`, RVA 0x8438, 0x06000155 |

Deliberate difference: the original hides a tag it has no setting for. NexTM
keeps it visible, so maintenance text is never dropped because a tag was not
recognised. NexTM also does not read the nested `<applicable andOr>` form.

## Notes

Categories are the reader's own words; the filter lists "All" plus the ones in
use, sorted (IADS4.exe `refreshCategories`, RVA 0x250D8, 0x06000bf6). "All"
shows every note; any other choice shows exactly that category (IADS4.exe
`BookmarksViewModel::FilterBySelectedCategory`, RVA 151728). Export takes the
open manual's notes in the chosen category.

| Rule | Where |
|---|---|
| Export to Excel and import from Excel | Annotations `ExportNotesAsExcelAsync`, RVA 13532; `NoteImporter::ImportNotesFromExcelAsync`, RVA 18360 |
| A note already held is not imported twice | Annotations `AnnotationsService::AreNotesDuplicate`, RVA 13812 |

The file: one sheet, "Notes", with columns Dataset Id, Document Id, Category,
Title, Text, Link, Created by, three empty ones and a hidden Attachments. The
link reads `iadsx:<manual>?file=<document>&id=<element>`. A row needs the
manual, the document, a title, an author and text. A document is named by its
root `docid` (with the publication type in front), else its work package number,
else its `id`, else its file name. The column layout was checked against a
spreadsheet exported by the original.

## Look

Colours follow the NexTM brand kit, as asked: Signal Red `#C8102E` (actions and
current markers), Service Blue `#0B3A8C` (title band, selection, links), Night
Blue `#071E4A` (menus, toolbar, status line), Silver `#C5CBD3` (dividers), Mist
`#EEF1F5` (side panels). Fonts and layout are unchanged. Warnings, cautions,
notes, applicability tags and the CUI band keep the manual's own conventions:
warning `#CD0000`, caution `#EEC900`, note `#36648B`, applicability tags yellow
on black (embedded `40051C` style sheet). The program icons were cut from the
approved preview sheet. Sizes of the menu, toolbar and side
panel are measured from the screenshots of the original: they live in compiled
screen layouts that were not read. The screenshots are at 125 % scaling, so the
window is drawn at 0.8 to match them (not on Android).

## Measured speed (this computer, development build)

| Manual | First-time preparation | A search |
|---|---|---|
| Large package A, 605 MB | about 8 s | under 15 ms |
| Large package B, 2.5 GB | about 45 s | under 0.1 s |

## References and links

| Rule | Where it comes from |
|---|---|
| A reference reads as its `callout` words when it has them, otherwise as words made from its target; `pretext` and `posttext` go either side, and "Figure Figure", "Table Table", "Step Step" lose the repeat. Nothing to show reads "[Unresolved Link]". For a target on the same page that has no number, the words are its heading (the id may sit on the `title` itself), "Item n" for an item number, "step n" for a step, a task's heading, else its first eight words (an estimate: the original's wording for these is not known); only an id found nowhere keeps "[Unresolved Link]" and leads nowhere | IADS.Legacy.Documents `Document::CreateAnchor`, RVA 0xC524 (50468), 0x060000f4 |
| `xrefid` points at any element; the target says whether it is a figure, table, step or item | Read from the manuals' own markup |
| A `<link>` to a file in the package takes its words from the `<title>` inside it; a PDF opens in the drawing panel with its package path above it and a way to open it outside | reference/picture-15 to 17 |

## Troubleshooting

| Rule | Where it comes from |
|---|---|
| A logic tree opens with only its first block. A chosen answer stays, the others go, what it means is written beside it, the block it names appears, and UNDO takes it back. With nothing but endings, all show | `js/document_ts.js`, class `Troubleshooting` |
| Disconnect, follow-on maintenance and closing requirements wait until an ending is reached | Same |
| Written out in full, each answer says " - GO TO STEP n"; an ending closes with END OF TASK | Same; troubleshooting style sheets |
| A diagnostic page's tests and results appear as their conditions are met. Within a block each part waits for the one before; the page's tests do not wait for each other | IADS.CrossPlatform.Interactivity `ContentBlock::IsChildEnabled` RVA 13344, `ContentBlock::EvaluateState` RVA 13448, `DocumentInteractivity::IsChildEnabled` RVA 15136; StandardSupport `InteractivitySupport::ParseInteraction` |
| `if` / `else if` / `else`: the first arm whose condition holds | Interactivity `IfElement::EvaluateState` RVA 15836 |
| A condition naming nothing is met; one with no answer yet is not. "or" and "exclusive or" use the side that is known; text compares letter for letter | `InteractiveElement::IsExpressionMet` RVA 19048; IADS.CrossPlatform.Expressions `BinomialExpression::Evaluate` RVA 8544, `MonomialExpression::Evaluate` RVA 10212 |
| Yes/no questions read YES and NO, or PASS and FAIL, or TRUE and FALSE; several choices at once need Submit; a typed reading has its prompt, a box and Submit | Interactivity `Menu::OnUserInput` RVA 21684; troubleshooting style sheets |
| An answer given as a value reads as the value | Same style sheets |
| The reason for a test, parameters sent to equipment and fault variables' wording are not shown | 40051C style sheet (`display: none`); no code in the program reads the fault wording |
| A result is on pale yellow; a line closes each test | 40051C style sheet |

NexTM cannot drive diagnostic equipment, so it opens a test on **Manual
Diagnostics** (the original opens on automated) and says so where a "Run
Diagnostic" button would be. The "step not applicable" line for a step's own
condition is not made; none of the manuals read here use one.

## Page styles

| Rule | Where it comes from |
|---|---|
| Warnings, cautions and notes are boxed wherever they are written, including between the blocks of a logic tree and the rows of an inspection table. A `csi.alert` reads "CSI WARNING"; hazard and emergency read "WARNING" | 40051C style sheet; the page style sheets |
| Standard words the file leaves out: CONDITION/INDICATION, CORRECTIVE ACTION, MALFUNCTION, SYMPTOM, SIGNAL NAME and the rest, TESTING - BRANCH n, OPERATIONAL CHECKOUT TEST PROCEDURE n, HOW TO USE | Same |
| Steps number through a whole logic tree or inspection page; checkout steps read procedure.branch.step; `label` wins and `nonum` is not counted | Step style sheet |
| Troubleshooting indexes, tool, parts-number, stock-number, component and expendable lists are tables with the original's headings | Their style sheets |
| A drawing's legend, tables and sheet subtitle are shown; a kit lists what it includes | Figure and parts style sheets |

Checked by laying out every page of 16 manuals: every warning, caution and note
came out boxed. The original has other style families (S1000D, MIL-STD-63029,
USMC) with their own rules; NexTM has not been given them, and none of the
manuals read here use them.

## Drawings

A CGM drawing can change its defaults, including how its numbers are written, in
a "metafile defaults replacement" element (ISO 8632). NexTM reads those; before
it did, some drawings came out as a black shape.

Damaged pictures: a PNG or packed file that stops early shows the part that is
there; a drawing saved in an older text encoding is converted first; a picture
that is empty in the manual (some manuals list a zero-length file) says so in
plain words.

## Parts lists

| Rule | Where it comes from |
|---|---|
| An item with more than one callout is written with "+" and offers "Sheet N" for each, N being the place of the sheet among the figure's sheets | IADS.Legacy.RenderingAssets.Embedded parts list style sheet, `plitem` / `pi.item` templates |
| A table from 851 px of view width, a card with labels below it | Same assets, 40051C style sheet, `._parts_list` |
| Column widths 60, SMR as wide as its words, 135, 60, 140, the rest, 50, 100 px | Same |
| Supplemental lines (REFDES and the rest) show under the description and can be put away | Same, `_supplemental_info`; reference/picture-20 |

The original opens the sheet list when the pointer rests on the item; here it
opens on a click, as asked.

## Moving between assemblies, the cart and parts spreadsheets

| Rule | Where it comes from |
|---|---|
| An item with `nha_item` has an up arrow, "View next higher assembly", leading to the line named by `nha.ref` | 40051C parts list style sheet, `_nha_button` |
| An item with `part.breakdown.ref` has a down arrow leading to that work package (original tooltip "View part breakdown"; worded "View parts breakdown" as asked) | Same, `_breakdown_button` |
| Only source codes beginning P, or XB, XC, XD, can go in the cart | Same, `_cart_button` |
| Adding a line already in the cart orders one more of it; a new line orders 1 | IADS4.exe `DocumentViewModel` `AddItemToShoppingCartAsync`, lambdas RVA 275067 and 275116 |
| A cart export is offered as "Shopping Cart Export" | IADS4.exe `ShoppingCartViewModel` `excelCommand_Executed`, RVA 311056 |
| A parts-list export is named `<document id>_parts_info.xlsx` | IADS4.exe, RVA near the "_parts_info.xlsx" string in `ContentViewModel`'s Excel command |
| Sheet layout: "Title" and "FNC Group" lines, 24 column headings on row 4, columns past Qty hidden when empty, sheet named from the first 30 characters of the title, empty quantity written as 0 | The parts spreadsheet saved by the original and supplied with the request |
| A link to a publication or form in a list (`pubident`) reads as its number | reference/picture-25 |

On the sample work package the 38 filled cells, the sheet name and the hidden
columns match the original's file. The cart spreadsheet's columns (those the
cart shows, then TM and work package) and where `applic` goes in a parts export
("Additional Info") are **estimated**: attribute-driven column mapping in
`IADS.CrossPlatform.ExcelMapping` was not traced to them. "USABLE ON ASSEMBLY",
"INTERCHANGEABILITY" and "DESCRIPTION FOR LOCATION" stay empty; the 40051C
document type definition has no element for them.

## Keyboard

These are ours, not the original's: the keys Windows, Linux and Android
keyboards already use. Tab, Shift+Tab, Enter, Esc; F6 and Shift+F6 between
parts of the window; arrows, Page Up/Down, Space, Home, End to scroll; arrows in
the contents tree; Ctrl, Alt and function-key shortcuts as listed in the app's
help (F1). Android's Back key goes back. Tested on Android (Hotwav TAB R9 Pro); little used on Linux.

Scroll bars are 8 px wide at rest and 17 px under the pointer (chosen, not
taken from the original).

## Not carried over

Online data updates, online change-request submission, attachments on notes,
3-D models, search suggestions while typing (live results take their place), and
sound inside the built-in video player (a button hands the video to the
system's player).

## Prototype additions (viewer-standard behaviour, not in the original)

Released in 1.3.2. They follow the public MIL-STD-40051E viewer rules, with two
exceptions (no deficiency reporting, no automated logistics); NexTM is not
authorised or compliant (see GOVERNANCE.md, section 1).

- Change bars: a 3 px black bar 9–12 px left of each top-level block whose
  `inschlvl` equals the root's `chngno` (a change inside a nested block marks
  the outermost block). Earlier changes get none. The bar's hover/press text
  is "Change N: comment" and the `changeref`. In print: a 2 pt line at
  `MARGIN − 8`, and "Change N" bottom right.
- Printed footer: "WP <number>" left, "Printed copy: destroy after use" on a
  second row, "Printed YYYY-MM-DD HH:MM" right, and a bold "End of work
  package" line after the last block.
- Restore Initial View: panels 320/400 wide, contents panel, drawing pane shut,
  split 0.4912, drawing zoom reset, not full screen; page and tabs kept.
- Print Screen: the window's picture as a one-sheet landscape PDF.
- Table header rows stay at the top while a long table (no sideways scroll)
  is scrolled past; at least 24 px of body must still show.
- Links: underlined, purple (#6A2C91) once followed in this session; the
  setting "Links as in the original" turns this off.
- Lists of figures and tables: from the manual's id index (every numbered
  figure or table, in book order); each opens at its element id.
- Defined terms: hovering (or press-and-hold) a term reference shows
  "TERM: meaning", cut at a word after 600 characters.
- Not handled: deleted-content marks (`delchlvl`) are not hidden or flagged.
