# 漫画ビューア

A Windows desktop manga viewer for pointer and keyboard. No mobile, web or
terminal target. One window: a 40 point strip of tabs that is also the title
bar, and under it either a shelf or an open book. The shelves come first, then
the books; there is always one shelf. Each has its own folder, search, order and
choice, and is as it was left when it shows again.

## Foundation

- Colors are theme roles only. The app adds seven to theme.json: `selected`
  (a chosen tab, folder or cell), `mark` (the mark of a chosen cover) with `on-mark` for ink on it, `unmarked` (the line
  of a mark not set, which is `on-mark` inside in dark too: it lies on paper),
  `favorite` (the star of a favorite), `scrim` (what dims the window behind a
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
- A long title is cut around its volume (`ui::title`), which always shows.
- Icon-only buttons have a name, and a tip with their shortcut. A menu shows
  the first key of a command at its end.
- What asks something before it acts, or opens a dialog, ends in "…".

## Shelf

Registered folders on the left, their books as covers on the right. Folders
are searched to any depth; a book is an archive or a folder that holds
pictures. A cover shows its title on two lines. How far a book was read is not kept, but for a closed tab brought back in the same run. A
click moves the focus there, a double click or Enter opens the book in a tab,
the middle button opens it behind, and Ctrl chooses it. The focus stays with its book when others come or the order changes by itself. Shift and Ctrl with the keys choose as in Explorer,
except that moving by itself never lets go of what is chosen. Covers have no
tip: the details panel has the whole title. The focus ring shows
after a click too, and the covers have the focus whenever the shelf comes up. The
grid is one stop of Tab; the arrows move in it, and it scrolls only as far as
it takes to have the whole cover in view. Favorites are a place of
their own beside the folders. A star is on a favorite's cover, and comes under
the pointer on the others. On the right a 248 point panel says what is known
of the book in focus; it can be put away, and leaves by itself when the covers
need the room; its button is off then. With one book chosen it tells of that
one, wherever the focus is; with several of them together: how many, their size,
their titles. What is done to a chosen book, by key or menu, is done to all that
are chosen. The search stays in the bar
while books are chosen, as "all" is what it finds; Escape or the button in it clears it, and down leaves
it for the covers. Choosing is off where there are no books. As choosing begins or ends the bar's
buttons change, and the focus one of them had goes to the covers.

## Reader

Pages are read right to left unless the book is set otherwise, two at a time,
with the cover alone; that button is off page by page. The pages are no stop of
Tab, as the keys turn them anyway. A wide page is a spread by itself. The slider runs the
way the book is read. The book can be deleted from its bar, always after a
question; its tab closes, and comes back if the file could not go. In full screen the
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

## Shortcuts

A 600 point dialog over the window lists every command under where it works.
A command has any number of keys, each a chip with a button to take it off; the
plus waits for one more and shows its ring meanwhile. A key another command has
is only taken after a question in the row itself; one with a fixed use says why
not. Changes hold at once and are saved: there is nothing to confirm. The button
for the first keys shows only on a changed row, in room of its own before the keys, so no row
moves and the pluses line up with the close button. Tips and spoken hints name the keys as they are now, with the characters
of the keyboard in use. No shortcut runs while the dialog is open.

## Motion inventory

- All controls: hover, press and selection colors over 120 ms ease-out;
  buttons scale to 0.97. Zero under reduced motion.
- Turning a page: instant, on purpose. It is the most repeated act in the
  app, and any transition delays reading. The page before stays until the
  next is ready, so nothing flashes.
- Selected segment: the raised option fades over 120 ms.
- Covers: fade in over 180 ms once made; instant under reduced motion.
- Choosing books: the marks and the line around a chosen cover fade over
  120 ms. The toolbar swaps at once: it is another set of commands.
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
- Files dragged over the window: the drop wash fades in over 120 ms. What a
  drop would do shows once the files are looked at.
