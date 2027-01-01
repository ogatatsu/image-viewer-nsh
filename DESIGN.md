# 漫画ビューア

A Windows desktop manga viewer for pointer and keyboard. No mobile, web or
terminal target. One window: a 40 point strip of tabs that is also the title
bar, and under it either a shelf or an open book. The shelves come first, then
the books; there is always one shelf. Each has its own folder, search, order and
choice, and is as it was left when it shows again.

## Foundation

- Colors are theme roles only. The app adds eight to theme.json: `selected`
  (a chosen tab, folder or cell), `mark` (the mark of a chosen cover) with `on-mark` for ink on it, `unmarked` (the line
  of a mark not set, which is `on-mark` inside in dark too: it lies on paper),
  `opened` (the badge of a book that has a tab, the same in dark as it lies on covers too,
  and not `mark`, which means chosen), `favorite` (the star of a favorite), `scrim` (what dims the window behind a
  dialog), and `stage` (the surface around the pages,
  a step off the background so white pages have an edge). It also deepens
  `muted-foreground`, `ring` and `destructive`: text keeps 4.5 to 1 and the
  ring 3 to 1 on `selected` and `stage` too, not only on the background.
- Sizes come from `ui::size`: 4 point steps, 28 point controls, 13 point
  text, 6 point corners (4 inside a padded control).
- One icon family, Lucide, drawn by `ui::icon`.
- The app's own icon is an open manga on the blue of `mark`: panels cut by
  slanted gutters, and a shout in focus lines. Under 48 pixels it is drawn
  anew with fewer shapes on whole pixels (`assets/icon-small.svg`).
- Hover is the `muted` wash, selection is `selected`, pressing scales a
  button to 0.97 and deepens a row. Keyboard focus is a 2 point ring.
- A tab takes the strip's whole height, though its fill is 28 points: the top
  edge of the screen is the easiest place to hit.
- Tabs share the strip from 200 down to 144 points each. Past that they scroll,
  by the wheel too, and fade out over 24 points where there are more. The
  buttons and 40 points to drag by always keep their room, and the tab shown
  is always in view.
- A closed tab comes back where it was, the latest first: a book at its page, a
  shelf as it was left. Books deleted do not. A tab's menu has this beside the
  key; it is dimmed while there is none. The tab is there at once, as a new one.
- A book can have any number of tabs, each with its own page and way of reading. A
  copy of a tab comes right after it, at its page, and shows.
- A shelf's tab says what it searches for, then its place. The tip of a tab has the
  folder under the name, which is read out too where two have one name. Tabs of the
  same book have the page there as well, and read out.
- A long title is cut around its volume (`ui::title`), which always shows.
- Icon-only buttons have a name, and a tip with their shortcut. A menu shows
  the first key of a command at its end.
- Tab goes as the screen reads: the strip of tabs, the sidebar, the bar, the
  covers, the details.
- What asks something before it acts, or opens a dialog, ends in "…".

## Shelf

Registered folders on the left, their books as covers on the right. Folders
are searched to any depth; a book is an archive or a folder that holds
pictures. A cover shows its title on two lines. How far a book was read is not kept, but for a closed tab brought back in the same run. A
click moves the focus there, a double click or Enter opens the book in a tab,
if none has it, or shows the tab of it shown last; the middle button always opens it in a new one behind, and Ctrl chooses it. The focus stays with its book when others come or the order changes by itself. Shift and Ctrl with the keys choose as in Explorer,
except that moving by itself never lets go of what is chosen. Covers have no
tip: the details panel has the whole title. The focus ring shows
after a click too, and the covers have the focus whenever the shelf comes up. The
grid is one stop of Tab; the arrows move in it, and it scrolls only as far as
it takes to have the whole cover in view. Favorites are a place of
their own beside the folders. A star is on a favorite's cover, and comes under
the pointer on the others. A book that has a tab, of
whichever shelf, has a badge at the bottom left of its cover, with an icon and
"開いています", which is read out after the title. On the right a 248 point panel says what is known
of the book in focus; it can be put away, and leaves by itself when the covers
need the room or there are none; its button is off then. With one book chosen it tells of that
one, wherever the focus is; with several of them together: how many, their size,
their titles. What is done to a chosen book, by key or menu, is done to all that
are chosen. The search stays in the bar
while books are chosen, as "all" is what it finds; Escape or the button in it clears it, and down leaves
it for the covers. Choosing is off where there are no books. As choosing begins or ends the bar's
buttons change, and the focus one of them had goes to the covers.

## Moving, naming and history

Books go to a registered folder, chosen in a 440 point dialog no taller than its
rows. A row has the folder's name over its path, as two may share a name; one
that cannot be chosen is dimmed and says why ("未接続", "今の場所"). The first
other one has the focus, the arrows go between them, and choosing is the whole
answer: there is no question after it, as the move can be taken back.

A new name is asked for in a dialog as wide as the shortcuts', as names are long, and no taller than
its field. The name is all chosen at first; the extension, or the ".part1.rar" of a split RAR, stays
and stands after the field. What cannot be a name is said under the field as it is typed, and
what the files say against it (another has it) once it is given: the dialog stays with what was
written. The button is off until there is another name that can be. Enter gives it, Escape puts the
dialog away. One book at a time: with several chosen the command is dimmed. It ends in the card of a
move with "元に戻す", and the covers scroll to the book where its name takes it.

What a move says is a 360 point card in the corner, clear of the reader's bar.
While it lasts, and only after 300 ms, the card has the count, the title, a bar
and a button to call it off. Then it says what became of it, with "元に戻す" for
10 seconds, which stop while the pointer or the focus is on the card or a dialog
is over it. Books that stayed are told of in an alert, by reason, and stay
chosen. Only one move or deletion runs at a time: the buttons are off meanwhile.
A deletion has a card after 300 ms too, with the count alone, as it cannot be
called off. Closing the window during a move asks first. During a deletion it
waits: the card says so, and the window goes once it is done, or stays to tell of
what could not go. A book is only taken back if it still is the one that was moved.

A deletion ends with the same card and the same 10 seconds: "元に戻す" takes the books
out of the Recycle Bin, never over what has their name by now, and brings their tabs
back at their pages. The one on screen is shown again unless another was chosen since.
Only the last move or deletion can be taken back.

What could not be saved is told of in a card too, with "もう一度保存". It stays until it
is closed or all is saved, and comes back when a save fails again. Closing the window
asks while something is unsaved. Cards are 12 points from the corner, over the bar a book has there.

"エクスプローラーで表示" shows the nearest folder left if the file is gone, and an
alert if there is none. A book that did not open offers "標準のアプリで開く" beside it,
but not a folder without pictures, where both would show Explorer.

The clock beside the button that registers folders opens the history, a dialog
as tall as the shortcuts' with a virtual list: title and time, what was done, why
not, and from where to where. It keeps everything until it is cleared, after a
question. In a bar under 660 points the buttons to move and delete are icons.

## Reader

Pages are read right to left unless the book is set otherwise, two at a time,
with the cover alone; that button is off page by page. The pages are no stop of
Tab, as the keys turn them anyway. A right click on them has the shelf's menu for the
book; the menu of its tab, which the keyboard reaches, shows it in Explorer renames
and moves it. Moving is there only for books of the shelf. A wide page is a spread by itself. Transparent pages lie on white paper, in dark too. The slider runs the
way the book is read, and counts pages, as it is read out; a key goes a spread on. The book can be deleted from its bar, always after a
question; its tab closes, and comes back in its place and at its page if the file could not go. In full screen the
strip and the bar leave the page. Each comes back by itself: when the pointer
touches its edge, until it is 12 points clear of it, or when Tab brings the
keyboard into it, until that leaves, the page is pressed or Escape puts it away.
Full screen always starts with both away, and a change of tabs leaves the strip
where it is. The pointer hides after resting on the page for 2 seconds. On the
shelf the strip stays. As the window has no buttons there, the strip ends in one
that leaves full screen, over the shelf and a book that did not open too.
Dragging the strip takes the window out and goes on moving it; Win with left or
right takes it out and to that half of the screen. Leaving it any other way, Win
with down too, puts the window back as it was, maximized or not.

## From book to book

Past its last page a book offers the next one of the shelf it was opened from, as that
was then, and before its first page the one before. The offer is a card of up to 360
points, low in the middle and clear of the bar: the name, cut around its volume, and what
to do. Turning again goes there, and so does a press on the card. It stays for 4 seconds,
longer under the pointer, and goes at once when a page is turned. A turn within 300 ms of
the last is part of the same go and never leaves the book; nor does a key held down.
Backwards the book before shows its last page. The card is no stop of Tab: the keys that
turn the pages go there.

The buttons at the ends of the slider go there from any page, each on the side the pages
turn to: the next book is on the left in one read right to left. They are off where there
is none, and then the key and turning say "最後の本です" or "最初の本です" in a card as wide
as that. The other book takes the place of this one in its tab, whatever other tabs have it
open. Gone back to in the same tab, a book is at the page it was left
at. Books passed this way are not closed tabs. A book that does not open has both buttons
on the same sides, the next one as the primary, over what can be done to the file. Turning
there offers the book beside it, as past an end.

A book not opened from a shelf has those of its folder beside it, by name.

## Shortcuts

A 600 point dialog over the window lists every command under where it works.
A command has any number of keys, each a chip with a button to take it off; the
plus waits for one more and shows its ring meanwhile. A key another command has
is only taken after a question in the row itself, which says where the other works if
two have one name; one with a fixed use says why
not. Changes hold at once and are saved: there is nothing to confirm, so the button that
closes a dialog like this is never the primary one, and those at the start of its
foot are filled, in line with the contents. The foot has the dialog's own color. The button
for the first keys shows only on a changed row, in room of its own before the keys, so no row
moves and the pluses line up with the close button. Tips and spoken hints name the keys as they are now, with the characters
of the keyboard in use. No shortcut runs while the dialog is open.

## Motion inventory

- All controls: hover, press and selection colors over 120 ms ease-out;
  buttons scale to 0.97. Zero under reduced motion.
- The slider: its line darkens under the pointer, and a halo of 5 points around the
  thumb shows on hover and darkens on a press, over 120 ms.
- Turning a page: instant, on purpose. It is the most repeated act in the
  app, and any transition delays reading. The page before stays until the
  next is ready, so nothing flashes.
- The offer of the next book: comes as the card of a move, and goes at once, as an answer
  to a turn. Its wash under the pointer and a press is color over 120 ms.
- Going to another book: at once, with the spinner of opening a book if it takes long.
- Selected segment: the raised option fades over 120 ms.
- Covers: fade in over 180 ms once made; instant under reduced motion.
- The shelf: a slow wheel moves it notch by notch, a fast one farther, and it
  coasts on (NSH's `wheel_momentum`). Plain notches under reduced motion.
- Choosing books: the marks and the line around a chosen cover fade over
  120 ms. The toolbar swaps at once: it is another set of commands.
- The badge of an open book: comes and goes at once, as an answer to the click that
  opens it behind, and as covers scroll by.
- The star on a cover: fades over 120 ms and scales when pressed; its shape
  swaps at once.
- Full screen chrome: the strip and the bar slide 40 points over 180 ms
  ease-out; instant under reduced motion.
- Tabs: the strip scrolls to the tab shown; at once under reduced motion.
- Opening a book: a spinner, only after 200 ms.
- Scanning: the icon of the refresh button spins, and the button stays, with its
  focus; under reduced motion only its label changes.
- The details panel: in and out at once, as the covers are laid out anew with
  it. Facts still being read show as "…".
- The shortcuts dialog: fades in and out by the system's dialog motion. Chips,
  the waiting field and notes in it come at once, as answers to a press.
- A new name: as the shortcuts dialog. What is wrong with it shows at once, as an answer to a key; the
  field's line changes color over 120 ms.
- Choosing a folder, and the history: as the shortcuts dialog. The rows answer
  hover and press with color over 120 ms, as the folders on the left do.
- The card of a move: fades in and rises 8 points over 180 ms ease-out, fades out
  over 180 ms; its bar follows over 120 ms. Instant under reduced motion.
- The card of a deletion: comes and goes as the card of a move; its icon spins.
- Files dragged over the window: the drop wash fades in over 120 ms. What a
  drop would do shows once the files are looked at.
