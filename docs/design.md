# Defenestrate design

Defenestrate is a toy desktop environment, not a daily driver. You walk around
a first-person 3D world where applications are literal windows on the wall. The
name is a pun on throwing things out of windows, and closing an app does that.

The choices below were made on 2026-12-30 from an interactive mock-up. How it is
built, and how far that has got, is in [architecture.md](architecture.md).

## Contents

- [The world](#the-world)
  - [The walls](#the-walls)
  - [Getting around](#getting-around)
  - [The lift](#the-lift)
  - [The portal gun](#the-portal-gun)
  - [What you hold](#what-you-hold)
  - [New windows](#new-windows)
  - [The Rolodex](#the-rolodex)
  - [The map](#the-map)
  - [The clipboard](#the-clipboard)
  - [The beeper](#the-beeper)
  - [Telling the time](#telling-the-time)
  - [Setting the time](#setting-the-time)
  - [Day and night](#day-and-night)
  - [The battery](#the-battery)
  - [The Walkman](#the-walkman)
  - [The ear buds](#the-ear-buds)
  - [The coffee](#the-coffee)
  - [The boom mic](#the-boom-mic)
  - [The permission slip](#the-permission-slip)
  - [The home room](#the-home-room)
  - [The roof](#the-roof)
  - [The antenna](#the-antenna)
  - [The server room](#the-server-room)
  - [The monitors on the desk](#the-monitors-on-the-desk)
  - [Workspaces](#workspaces)
  - [Leaving: lock or log out](#leaving-lock-or-log-out)
  - [Falling asleep](#falling-asleep)
  - [Shutting down](#shutting-down)
  - [The camera and the camcorder](#the-camera-and-the-camcorder)
  - [A session of its own](#a-session-of-its-own)
  - [The filing cabinet](#the-filing-cabinet)
  - [Moving, copying and trashing files](#moving-copying-and-trashing-files)
  - [Emptying and exploring the trash](#emptying-and-exploring-the-trash)
  - [The matches and the candle](#the-matches-and-the-candle)
- [Visual style: cozy low-poly office](#visual-style-cozy-low-poly-office)
- [Windows](#windows)
  - [Focus](#focus)
  - [Readable text](#readable-text)
  - [Fullscreen](#fullscreen)
  - [Staying, carrying and closing](#staying-carrying-and-closing)
  - [Menus and dialogs](#menus-and-dialogs)
- [Sounds](#sounds)
- [Not decided](#not-decided)

## The world

| On disk | In the world |
| --- | --- |
| Directory | A room |
| Subdirectory | A door with its name on a sign; `../` is the door behind you |
| Directory with many subdirectories | A room with a lift instead of doors |
| Files | Folders in the room's filing cabinet |
| Symlink to a directory | A portal, signed with its target, that takes you to that room. With many, the lift goes to them |
| Symlink to a file | A folder with a glowing, dashed, portal-coloured tab |
| Broken directory symlink | A boarded-up portal that still names its target |
| Broken file symlink | A grey folder with its name struck through |
| Nothing | A workspace: a room with only walls for windows |
| Nothing: systemd's units | [The server room](#the-server-room), behind a steel door at home |

The lift comes with more than six subdirectories, or more than two symlinks
to directories. Only the kind that does not fit leaves the walls.

### The walls

Chosen from a design with walls to scale, on 2026-12-31.

- **At least 30 cm of bare wall** is between any two things: windows, doors,
  portals, the lift, the arch at home and the cabinet, with their frames and signs.
  Only [the clock](#telling-the-time) hangs closer, 5 cm above the main window, as
  there is no more room below the ceiling.
- **The front wall** has the first door or the lift, the main window, a second
  window and the cabinet, but no portal. Those are on the side walls, near the
  entrance.
- **Portals** float 30 cm above the floor, so that neither they nor the glow of a
  gun's portal touch the skirting. They reach as high as a door.

Not chosen: keeping a portal on the front wall, which makes both windows there 18%
narrower; only one window there; and a wider room, which moves everything at home
and does nothing for the side walls.

### Getting around

- Walk into a door or portal, or click it from anywhere in the room. The
  picture fades briefly between rooms.
- Going down, or through a portal, you come in at the entrance with `../`
  behind you. Going up, you come out of the door you went down by.
- The way back through a portal is not `../`, which leads to the parent of
  where you are now.
- Space makes you hop, whatever you hold. It gets you over nothing and does
  nothing else. Holding it down does not bounce.
- A door you may not open, or a boarded portal, says so and stays shut.

### The lift

Chosen from a second mock-up, on 2026-12-30.

- It stands open where the first door would be, facing you as you come in. If
  it is for directories no doors stay beside it, which leaves room for two more windows.
- Walk in or click it, and you face a board of names. Type part of one to narrow
  them down, then press Enter, or click a name. W, T and the rest are only
  letters here. Esc clears what you typed, then steps out. The release key
  steps out at once.
- The board lists everything, also what has a door or portal of its own. A
  directory you may not open, or a broken symlink, says so and the car stays.
- The car opens at both ends. It moves, the board slides aside, and you walk on
  into the new room: about a second in all, with no turning round. A symlink's
  portal is in the shaft, behind the board.
- `../` is a lift too when the directory above has one. It goes straight up. The
  board there highlights the directory you came from.
- A window you carry comes along. It drops out of view at the board, which it
  would cover.

Not chosen: a panel with a button for each directory, which is pages long for
hundreds; buttons for first letters, which do not help when names start alike;
and floor numbers, which would change with every new directory.

### The portal gun

Chosen from a third mock-up, on 2026-12-30.

- You start with the gun in your hands. Right-click or G fires it, so a left
  click that just misses a window never opens a portal. It is out of the way
  while you type, browse the cabinet or ride the lift.
- Its portal leads home, to the entrance of the home room. It is a ragged
  magenta swirl with a small house in it, and has no sign, so that it cannot be
  mistaken for a symlink. It is not one: nothing is written to disk.
- It needs 1.3 m of clear wall and slides up to a metre sideways to find that.
  It prefers a place with 30 cm free on both sides.
  It opens in the floor too, because a full room has no such wall left.
- It stays open until you fire again. The other end is in the foyer, signed with
  where it leads back to.
- A window you carry comes along: fire first, then pick it up, or switch to the
  gun and back.
- A new door that needs its place closes it. At home the gun only fizzles.
- The guns on the rack at home lead to [workspaces](#workspaces) instead.
- [The map](#the-map) opens such a portal too, behind you in the room it takes you to.

Not chosen: seeing home through the portal, which means drawing a second room
every frame; and a house-shaped hole, more an icon than a portal.

### What you hold

Chosen from a sixth mock-up, on 2026-12-30. There was a key to lock with too,
until 2026-12-31.

You have seven things with you from the start: the portal gun, a tablet, a
Rolodex, [ear buds](#the-ear-buds), a thermos of [coffee](#the-coffee), [a map](#the-map) and
[a clipboard](#the-clipboard). Any number of windows, files, photos and tapes can join them, and
the guns from the rack at home, the camera and the camcorder from the dresser
below it, and [the matches](#the-matches-and-the-candle) from the nightstand.

| In hand | Left click | Right-click or G |
| --- | --- | --- |
| Gun | Touches the room: doors, windows, the cabinet | Fires |
| Tablet | Touches the room | Raises it to type |
| Rolodex | Touches the room | Opens it to find an app |
| Ear buds | Touches the room | Puts them in, or takes them out |
| Thermos | Touches the room | Pours a coffee, or tops it up |
| Map | Touches the room | Unfolds it |
| Clipboard | Touches the room | Holds it up, to flip through what you copied |
| Window | Hangs it up, or throws it out of the real window | Raises it to use |
| File | Drops it in the cabinet, the trash can or the copier; else touches the room | Opens its folder, with buttons to [add it to the clipboard](#adding-what-you-hold) or put it back |
| Camera, camcorder | Touches the room | Raises it to your eye |
| Matches | Touches the room; strikes one at the trash can, the candle or nothing at all | Strikes one, or shakes it out |
| Photo, tape | Saves it in the cabinet, or throws it out of the real window; else touches the room | Holds it up, with a button to [add it to the clipboard](#adding-what-you-hold). A tape has one to play it too |

- **The wheel** goes from one to the next and round again. What you hold drops
  out of view and the next comes up. Passing something never uses it. First
  comes the gun that leads home, then those from the rack, the tablet, the
  Rolodex, the ear buds, the thermos, the map, the clipboard, the camera and the camcorder, the
  matches, and the windows, files, photos and tapes.
- **Tab** makes you look down into the bag at your left side, where everything
  lies as it happened to fall: differently each time, with your newest window on
  top. Click something, or press its number, and you look up with it in your
  hands. The wheel and Enter work too. Tab, Esc or the release key looks up
  again, to exactly where you looked before.
- **Space**, or the button at the bottom, jiggles the bag, and everything lands
  somewhere else. Things can be buried, and nothing promises that one jiggle is
  enough. Numbers and the wheel also reach what you cannot see.
- **Numbers** always mean the same thing: 1 to 5 are the guns from the rack, 6
  the gun that leads home, 7 the ear buds, 8 the tablet, 9 the Rolodex and 0 the
  thermos.
  Nothing else has one. While you walk, 1 to 5 draw those guns without the bag.
- Tab and Space only work while you walk. A window you type in gets Tab and the wheel.
- Right-click uses what you hold, so a left click still reaches windows, doors
  and the rest. Only a window in your hands changes that, the trash can, a match, whatever
  you hold up to your eye, and a file, a photo or a tape at the places that take
  one.
- **A window you hold** goes into the bag when you switch. You hold one at a
  time, and the bag takes any number. E hangs what you hold. With no window in
  your hands it picks up the one you aim at, or else takes out the newest. Q does
  not throw out what is in the bag.

**Raising a window** lets you use it from your hands, without hanging it up first.

- Raised, it is as large and as sharp as one you snapped to, but you stay where you
  stand. The release key lowers it, and you still hold it.
- Its menus and dialogs open in front of it, as on a wall. A dialog stays there when
  you lower it, and is the first to get the keyboard when you raise it again.
- What opens meanwhile waits until you lower it, rather than take its place.
- A card has nothing to type in until its app has opened its window.

**The tablet** has one terminal in it, which goes where you go.

- It is raised and lowered like a window you hold.
- The terminal starts the first time you raise it, in the room you are in. After
  that it keeps its shell, wherever you go. What you start from it drops into
  your bag, like any new window.
- When its shell exits the screen goes dark. The next one starts where you are.
- It stays on the tablet: it cannot be hung up or thrown out. T is for terminals
  to hang on a wall.
- Locking or falling asleep hides it with everything else, and gives it back as
  it was. Logging out
  asks it to close.

Not chosen: a tray, or a bag with a pocket for everything, which is tidier but
less silly; a ring around the crosshair, more a game's menu than a thing in the
world; a laptop, whose keyboard would take a third of the lines; a left click
that uses the tablet or the Rolodex too, which was tried but kept you
from clicking windows; a shell for each room; picking the tablet up at home
first; and a promise that nothing in the bag is ever quite buried, which
it kept until it had to hold more than one window.

### New windows

Chosen from an eighth mock-up, on 2026-12-31.

A new window drops into your bag. You take it out and hang it where you like.

- **You see it happen.** The bag swings up in the bottom left corner, the window
  falls in, and a line of text names it. If its app was started in another room,
  the text says which. Several at once fall in one after another.
- **It never takes the keyboard.** It arrives the same way while you type, and
  what you type goes on to the same window.
- **While windows wait,** the top of the bag stays in that corner, with up to
  five of them sticking out. Beside a window you type in it sinks as far as it
  must to leave that clear.
- A window belongs to the room you hang it in, not the one its app was started
  in.
- **What you ask for yourself comes to your hands:** a terminal from T, a file
  from the cabinet and a card from the Rolodex. The first two drop into the bag
  after all if you hold a window or type by the time they open, or if they take
  over ten seconds.
- **A window in the bag that closes** flies out of it and out of the room's
  window, and the text says so.
- **A prompt comes to your hands.** See [below](#prompts).
- A dialog stays with its window, also in the bag. The tablet's terminal stays on
  the tablet, and the terminal you start with hangs on the wall.
- On the porch nothing shows. The window is in your bag when you come back.

Not chosen: hanging in the first free spot, which may be behind you or in another
room; text alone, which is easy to miss; a number on a tag, which says how many
but not what; and letting a window vanish from the bag without a word.

#### Prompts

Some windows only ask you something, and do not say about which other window: for your
password, say, or for a file. In the bag you would miss them, and their app waits.

- **It comes straight to your hands.** What you held goes into the bag, also if that was
  another prompt. Right-click raises it, and then you can answer.
- **It never takes the keyboard by itself.** If you type in a window on a wall it is in your
  hands meanwhile. If you hold up a window or the tablet, or look into the bag or the Rolodex,
  it waits until you are done. A camera or a photo you lower for it. A caption names it
  either way, also over a window that fills the screen.
- On the porch nothing shows. You have it in your hands when you come back.
- It is as large as it likes, as dialogs are.
- **Which windows these are** we only tell by name, from a list of programs that show nothing
  else: the windows that ask for your password for the system, for the keyring and for keys,
  and the file pickers and questions of portals. Any other window goes into the bag.
- One that does say which window it belongs to is a [dialog](#menus-and-dialogs) of that,
  also if that is another app's, as with most file pickers.

Not chosen: hanging it on the window you used last, which may have nothing to do with it and
be behind you; giving it the keyboard, as you may be in the middle of a word, or of another
password; and taking any small window for one.

### The Rolodex

Chosen from a seventh mock-up, on 2026-12-30.

It opens every application but the terminals that T and the tablet give you. It
has a card for each one that asks to be shown in menus, with its name, icon and
a few words on what it is.

- Take it out of the bag, where it is number 9, or turn the wheel to it.
  Right-click, and it opens in front of you, at the app you opened last. You stay
  where you stand.
- **Type part of a name** to narrow the cards down. T and the rest are only
  letters here. Names that start with it come first, then those with a word that
  does, then those with it anywhere, then what only its description or keywords
  say.
- The wheel and the up and down arrows flip one card, left and right go to the
  previous or next letter, and Page Up, Page Down, Home and End go further.
- **Enter or a click on a card pulls it out**, with either button. A click beside it, Esc or the
  release key puts the Rolodex away. Esc first clears what you typed.
- It forgets which app you opened last when Defenestrate quits, because nothing
  is written to disk.

**The card is the window.** It slides out, the Rolodex drops away, and the card
grows a wooden frame on its way to your side: just under a second, in which you
can already walk. It says "Starting" until the app has something to show. Then it
turns over, and the app is on its back.

- You carry it like any window, and E hangs it, also before the app is ready.
  After that you hold the Rolodex again, ready for the next app.
- It always comes to your hands. To open several apps in a row, switch back to
  the Rolodex: cards can wait in the bag, also before their apps are ready.
- **An app that quits with an error** gets "Did not start" stamped on its card,
  which flies out of the window after four seconds.
- **An app that opens no window** within ten seconds gets "No window". The card
  goes away and the app keeps running. A window it opens later drops into your
  bag.
- **Q while it starts** throws the card out and stops the app.
- An app that runs already, such as a browser, may open the new window itself.
  The card still gets it, wherever the first one hangs. If an app opens two at
  once, the second drops into your bag.

Apps that need X11 open like any other, and go where others go. Some things about
them are different:

- Old ones, such as xterm, take no notice of how dense a display is, so their text
  is small on a dense one.
- X11 has one scale for everything. With displays of different scales, text in
  these apps may be too large or too small on one of them. The window itself fits.
- A menu stays open when you let go of its window. A click beside it in the app
  closes it.

Not chosen: a shelf of boxes in every room, which takes up a wall and holds only
a few; a computer on the desk at home, which is a walk away from wherever you
are; hanging the new window straight on the wall, which saves a key but makes
you choose the spot before you choose the app; R to open it from anywhere, since
the bag and the wheel are enough; and a list of recent apps on disk.

### The map

Chosen from a design with mock-ups, on 2027-01-01.

An old road map, folded tall and narrow: an accordion of four panels, folded once more
across the middle. Its terracotta cover says MAP. You hold it low on the left, and in the
bag it lies on top of the windows. It has no number: Tab and the wheel find it.

- **Right-click or G** unfolds it in front of you in six tenths of a second: it opens
  across the middle, and then the panels fan out one after another. You stay where you
  stand. Folding takes a little less.
- **It shows home**, every room with a window on a wall, the [workspaces](#workspaces)
  with windows in a row of their own at the bottom, and the room you are in, with a red
  pin, even without windows. A window on a monitor counts as home's. One in your hands, in
  the bag or on the tablet is in no room.
- **A room is its plan**, seen from above, with a lit pane in its walls for each window,
  where that hangs. The rooms are a tree of footpaths from home down through their
  directories. A directory with no windows, where the paths do not part, is only a name
  on the way: `git/defenestrate/` over `src`. Rooms outside home hang from `/`.
- With many rooms all of it gets smaller, and long names lose their middle. The tag has
  the whole path.
- **Point at a room** and it lights up, and a tag beside it says where it is and has a
  row for each window: a little picture of it, its app and its title. After six it says
  how many more. On a monitor the title says which display.
- **Click a room**, with either button, or pick one with the arrows or the wheel and
  press Enter. A click beside it, Esc or the release key folds it again, and you still
  hold it. So does the room you are in.
- **You arrive as through the portal gun's portal from home**: the picture fades, and
  you step out of the home portal, your back to it. It opens where a symlink's portal
  would, on the left wall near the entrance, or else the right. If neither has room it
  goes anywhere on the walls, and in a full room in the floor just inside. As with the
  gun, the portal that was open closes, and its other end is at home.
- Home itself needs no portal: you come in through the arch, and the portal that was
  open stays.
- **A room that is gone**, or that you may not enter, is struck out. The text says why,
  and you stay, with the map open.
- It folds by itself when something else comes to your hands, and when you lock, log out
  or fall asleep. Outside nothing shows that it was open.
- Nothing about it is written to disk.

Not chosen: a list like the lift's board, which is no map, and which the lift already is;
a building in section, with a storey for each depth of directories, where cousins end up
side by side; a tag with titles only, which cannot tell two browser windows apart; a room
that grows with its windows in it, which covers its neighbours; typing to narrow it down,
which a few dozen rooms do not need; and the portal on the back wall beside `../`.

### The clipboard

Chosen from a design with mock-ups, on 2027-01-02.

A green board with a brass clip and lined cream paper, always in your bag. It is the system
clipboard: whatever any app copies becomes a page, and the top page is what Ctrl+V pastes. The
wheel finds it right after the map. It has no number.

Copying makes a soft rustle and nothing else. Nothing comes up, and your hands stay as they
are.

- **Right-click or G** holds it up in front of you. Beside the page is a flag for each of the
  others, eight at a time, and below them how many more there are.
- **Flip** with the wheel, the arrows, Home and End, or by clicking a flag. That changes nothing
  yet.
- **Click the page, or press Enter,** and it goes on top: that is what you paste next. The
  clipboard goes down.
- **Delete** tears a page off. If it was the top one, you paste the next.
- **Esc**, right-click, G, the release key or a click beside it lowers it, with nothing changed.

| A page with | Shows | Pastes |
| --- | --- | --- |
| Text | Its beginning, and how many lines it has | The text, with its formatting where the app takes that |
| A picture | The picture and its size | The picture |
| Files | Up to six names, and where they are | The files themselves, or their paths as text |
| A photo | The photo | A PNG |
| A tape | The cassette and its label | An MP4 file |

- **The foot of a page** says which app it is from, and when.
- **The same thing copied twice** is one page, which moves to the top.
- **Files are always copied**, never cut, so pasting one never takes the original away. The page
  follows a file that you move with a cabinet. One that is no longer there is stamped GONE, and of
  several those that are left are pasted.
- **Something we cannot read**, such as the cells of a spreadsheet without their text, stays with its
  app. The page says so.
- **When its app quits** you can still paste what it copied. That ends only with the page.
- **Too large, or from an app that does not answer:** the page says so. You can paste it for as
  long as its app is there.
- It has room for 30 pages and 256 MB, of 64 MB each at most. The oldest go first.
- It is in memory, and logging out forgets it.

**A password stays secret.** A password manager marks what it copies, and that never gets a page
and is never read. A sealed envelope lies on top meanwhile, "Something secret", and you paste as
usual. Once the password manager takes it back, or you copy something else, the envelope is gone,
and you cannot flip back to it. A password manager that marks nothing looks like any other app.

**Locked or asleep** no page is drawn or handed out. What an app copies meanwhile becomes a page
once you are back. Programs that run already can still paste from one another, as they always could.

What you select and paste with the middle button goes from app to app as ever, and never becomes a
page. Nor does anything you type on [Pam's slips](#the-permission-slip), whose clipboard is hers.
A run in a window has the clipboard of the apps inside it, and not that of the desktop around it.

#### Adding what you hold

| In your hands, or in the open bag | Right-click or G | Then |
| --- | --- | --- |
| A file, or a copy of one | Opens its folder in front of you | **Add to clipboard**, or **Put it back** (**Discard** for a copy) |
| A photo | Holds it up | **Add to clipboard** |
| A tape | Holds it up | **Play**, or **Add to clipboard** |

- You still hold it afterwards. Nothing is dropped or saved, and nothing changes on disk.
- A second right-click or G does what the first used to do before there was a clipboard: it puts the
  file back, lowers the photo or plays the tape.
- In the open bag right-click opens the folder of a file. The others you hold up from your hands.
- A click on the folder opens the file in its app. Esc or a click beside it closes it, and you
  still hold the file.
- Once it is the top page, its button says **On your clipboard**.
- A tape on the clipboard is a file for as long as its page is there, so that other programs can
  read it. Save it in a cabinet to keep it.

Not chosen: a clipboard that comes up with every copy, which gets in the way; a number, which mean
the same thing for everyone already; a page for a password with its text hidden, which stays when
the password manager takes it back; showing nothing at all for one, where the top page would not be
what Ctrl+V pastes; taking every copy over at once, which tells its app that it has lost it, and
breaks moving cells in a spreadsheet; pinned pages and a history on disk, which would keep what you
forgot you copied; and a click with what you hold on the clipboard, which would have to lie
somewhere for that.

### The beeper

Chosen from an interactive mock-up, on 2026-12-31.

Notifications come in on a pager on your belt: a dark, bevelled thing of the
nineties with a green screen of four lines, a green and a red button, and four
arrows. A small grey display in its top edge has [the time](#telling-the-time), and
[the battery](#the-battery) if there is one.

- When a message comes, the beeper shakes, beeps and rises beside the corner of
  your bag with the first lines of it. After six seconds only its tip is left,
  with a light that blinks until you have read everything.
- **Its tip is always out**, for the time. Only the light says that something is
  unread.
- **It never takes the keyboard.** While you type it only rises as high as fits
  below your window. Usually that is just the tip. Then a message shows two lines
  for four seconds. Where there is no room even for the tip, those cover the edge
  of the window and the beeper is gone after them. A menu that hangs lower than the
  window counts as part of it.
- **R**, while you walk, lifts it in front of you. The arrows go through the text
  and from message to message, Enter reads on and Delete deletes. The wheel and
  clicks on its buttons work too. Esc, R or a click beside it puts it away.
- After the text come the things you can do: what the app offers, then **Go to
  window**, which takes you to its room and in front of it, and **Fetch window**,
  which puts it in your hands. Paging never does more than choose the first.

| Message | What it does |
| --- | --- |
| Low urgency | Neither shakes nor beeps. Only the light says so |
| Critical | Shakes longer, and stays up until you read it. While you type, for ten seconds. One that comes while you read another does so once you put the beeper away |
| Replaces another | Takes its place. Shakes again only after ten seconds, so a progress bar does not rattle |
| Has a time limit | Its actions go when that is up. What it said stays, unless it was only passing |
| Taken back by its app | Disappears |

- It keeps the last 50, forgetting the ones you have read first. Nothing goes to
  disk, so they last until you quit.
- **On the porch** it shows nothing, beeps for nothing and does not say how many
  there are. When you come back in it rises once for all of them.
- It beeps three times, briefly and quietly. `--no-beep` stops that, and an app
  can ask for silence.
- Its letters are dots. It has Latin letters of its own, and makes others from
  the system's fonts. Dense ones, such as many Chinese characters, are hard to
  read that small. Emoji become a smiley, a heart or a star.

In a window, the apps in here talk to a bus of their own, so their notifications come
here and those of the desktop outside stay there. The price is that they do not reach
that desktop's keyring, portals or settings service. Browsers may forget that
you signed in, for one. `--bus user` puts them on the desktop's bus, which
then shows their notifications, and the beeper only warns of a low
[battery](#the-battery). [A session of its own](#a-session-of-its-own) has no desktop
outside, so there they use your bus, and the beeper is on it.

Not chosen: keeping it in the bag, where you would not notice it, or on the
nightstand, where you would seldom be; a wider screen with smaller letters;
covering what you type in with all four lines, or never with anything but the
light; passing on everything but notifications to the desktop's bus, listening in
on that, or taking over only while nothing else shows notifications.

### Telling the time

Chosen from a design with mock-ups on 2026-12-31. The time is always in 24 hours.

- **On the beeper**, the display in its top edge has the date and the time. You see
  it while you walk, while you type if there is room for the tip below the window,
  and over every message when you hold the beeper up. It has no light of its own,
  so that it does not draw your eye from what you type.
- **On the wall**, a wooden clock hangs straight ahead as you come in, high on the
  front wall. It is in the same place in every room, at home and in workspaces. You
  also see it while you type in the main window. From far away you only see roughly
  what time it is. It has no numbers. From near by you can [climb up to
  it](#setting-the-time).
- **On the porch** there is no clock. Asleep, the alarm clock has the time.
- Photos and tapes show the clock on the wall. The beeper is only on a tape that you
  film with the camcorder lowered, like your hands.

Not chosen: a wristwatch, which needs another key; the time in the top line of the
beeper's screen, where it looks like when the message came; raising the beeper
until its screen shows, which is in the way; a larger clock further to the right,
out of view while you type; and a second hand, which always moves while you read
and needs a new picture every second.

### Setting the time

Chosen from a design with a mock-up to try out, on 2026-12-31.

The clock on the wall is the computer's. Turn its hands, and the computer's own time
changes, for everything that runs on it. That takes a [session of its
own](#a-session-of-its-own).

- **Click the clock** from within two metres. A step ladder swings in, and you climb three
  rungs in 1.2 seconds. What you held drops out of view. Esc, S or the release key takes
  you down again, to where you stood. That alone never sets anything.
- **A green work glove is the mouse.** Take the outer half of the dial to turn the minute
  hand, and the inner half to turn the hour hand by whole hours. The wheel and the left and
  right arrows turn by a minute, and up and down by an hour.
- **Winding past midnight changes the date**, and past noon the half of the day. Words
  below say all of it, such as "Click the red middle to make it Thu 31 Dec 22:10".
- **Click the red middle, or press Enter,** to set it. A tick, and words say what time it is.
- **If it does not work**, the hands whirl back for two seconds, with a ratchet that ends in
  a clunk. Words say why: you were not allowed, nothing could ask you for a password, or
  that is longer ago than the computer takes.

**The blue cable** from the clock to a socket beside it is network time. While it is plugged
in a light in the socket is green, and the hands only give a little: pull the plug first.

- Click the plug or drag it. It strains until the computer has answered, and then comes out,
  or springs back and words say why. Put it back the same way. The hands then run to the
  network's time by themselves.
- It shows what the computer says, never what you asked for. If another program turns network
  time on or off, the plug moves by itself.
- On NixOS, where the system's settings are its own, it is out until the computer restarts.
  Words say that, too.
- Climb down while it is out and you are told once more.
- There is neither cable nor socket if nothing could sync the time, or outside of a session.

**Your password** may be needed for either. Then Pam holds [a slip](#the-permission-slip) in front
of you, without being asked: you have just asked for it yourself. There is no hurry, as the
clock goes on meanwhile from what you set. Once you have signed you are still at the clock. You
can also put it away, climb down and sign it later.

**Nod off up there** and you sway, and fall off the ladder with a great clatter. You wake up on
your feet, below the clock, and it is as it was. `loginctl lock-session` leaves you on it.

| Elsewhere | What you see |
| --- | --- |
| On photos | The cable, but neither the ladder nor your glove |
| On your tapes | All of it |
| On other displays | Nothing |

- Whatever goes by the time follows at once: the beeper, [night](#day-and-night), and until
  when your coffee works. That still works for an hour, and you nod off no sooner.

Not chosen: setting the time as soon as you let go of a hand, which asks for your password
when you only want to look; a little lever beside the clock to set it; a calendar for the
date; a time limit for the password; and the plug as a mere light.

### Day and night

Chosen from a design with mock-ups on 2026-12-31. It gets dark outside, and the lamps
indoors do what a desktop's night light does.

- **Night is from 18:00 to 07:00.** It falls during the first hour and lifts during the
  last, a little each minute. `--night 20:00-06:30` changes the hours, and
  `--night never` keeps it day.
- **Warm light falls on everything indoors**: the room, apps, signs, captions, what you
  hold, and the other displays with their monitors. It takes out blue and some green, like
  light of about 4000 K. The room also goes a little dimmer, but apps do not, so what you
  read stays the brightest.
- **A lamp hangs in every room**, in the same place, clear of the clock and the windows as
  you come in and while you type. **Click its cord** for white light: then everything
  indoors has its own colours, while it stays night outside. Click again for warm light. A
  caption says which you would get.
- It is still so the next time you start. A small file keeps that,
  `~/.local/state/defenestrate/light`.
- By day the lamp is off. The cord then chooses for the evening.
- At home the lamps on the nightstands and over the desk come on too, and the foyer has one.
- **Outside** there are stars, and a moon in place of the sun. The houses and more of the
  building's windows are lit. The view painted on other rooms' walls and the lawn on empty
  displays change too. Lamplight does not reach any of that.
- The sun's patch on the floor fades, and a pool of lamplight takes its place.
- **The porch** is always in the evening, and sleep always dark.
- Photos and tapes show what you saw, so by night they are warm unless you pull the cord.

**Cost:** colours in apps are not true by night until you pull the cord. In a desktop whose
own night light is on, the two add up, unless you say `--night never`.

Not chosen: warm light on the room only, where the glaring apps are most of what you see;
following the real sunset, which needs to know where you live; the setting of the desktop
around it, which a session of its own does not have; and a switch on the wall, where the
one gap that is free in every room is behind the copier.

### The battery

Chosen from a design with mock-ups on 2026-12-31. A computer without a battery shows
nothing of this.

- **On the beeper**, the display in its top edge is longer, and has a battery and how
  full it is in percent before the date. A bolt takes the battery's place while it is
  plugged in and does not run down, also when it is full or stops at a limit such as
  80%. With a charger that is too weak there is no bolt. At 100 there is no room for
  the percent sign.
- Nothing on it blinks or moves.
- **At 15%** the beeper has a message: "Low: 15% left. Plug it in soon." **At 5%** a
  critical one takes its place: "Nearly empty: 5%. Plug it in now. Save your work."
- Plugging in takes the warning back, read or not. Each beeps once until you charge it
  for a minute. Unplugged sooner it comes back without a beep, so that a loose cable does
  not nag.
- They come from Defenestrate and from no app, so they also do with `--bus user`.
  A desktop around it may well warn you too.
- **On the porch** and asleep they neither show nor sound, like any message. So a
  locked laptop runs out in silence. Back in, the beeper rises once if it still matters.
- **In the camcorder** the battery has three bars from 67%, two from 34% and one from
  16%. Below that it is empty, and blinks with the red dot while a tape runs. A tape
  shows each change. Without a battery it only pretends: it loses a bar every half hour
  and never runs out.
- Two batteries count as one. Those of mice, keyboards and headsets do not count.

Not chosen: the same display without the weekday, or with only an icon beside it, which
does not tell 30% from 20%; the green screen, which you seldom see; a bolt inside the
battery, a blob at that size; a third warning at 10%; and a message when it is full.

### The Walkman

Chosen from an interactive mock-up, on 2026-12-31.

Beside the beeper hangs a blue and silver cassette player. It is the volume of the whole
computer, not only of the world. The volume and mute keys of the keyboard work it wherever
you are, and no app gets those.

- **Its top strip** has all that matters: ten lights for the level, an orange button that
  mutes, and a thumbwheel. Muted, the button stays in and glows, and the lights go dull but
  still show the level you come back to.
- **A volume key** makes that strip peek up, until two seconds after the last press. It never
  takes the keyboard, and covers the edge of a window only if there is no room below it.
- **V**, while you walk, lifts it in front of you. The label on the tape says where the sound
  comes out. The wheel, the up and down arrows and clicks on the thumbwheel turn it, and M
  or the button mutes. Esc, V, Tab, the release key or a click beside it puts it away.
- **A step** is 5%, up to 100%. If another program went further the last light is red, and
  quieter goes down from there. Louder unmutes, quieter does not. A held key repeats.
- **It is always the real volume,** also when another program changes it or you plug in
  headphones. It does not come up for those.
- Each step clicks, so that you hear how loud it is now.

| Where you are | What a volume key does |
| --- | --- |
| In the room, whatever you do there | Works, and it peeks up |
| Looking through the camera or the camcorder | Works, but you do not see it |
| On the porch | Works, and it peeks up without a click. It says nothing of your apps |
| Nodding off | Works, and wakes you |
| Asleep | Works. It stays dark, without the alarm clock |

- Locked, your apps play on, and you can silence them without a password. So can anyone who
  walks by, or make them louder.
- Nested in another desktop, that usually takes these keys first and shows a bar of its own.
- Without a sound server its lights are out, and words say that none answers.

Not chosen: a wheel on the beeper; a hi-fi at home, which is a walk away; a radio in the bag;
yellow, which draws the eye beside what you type in; a bar across the middle, as desktops
have; more than 100%, which distorts; clicking a light to jump there, where a slip could be
very loud; play and stop buttons; and passing the keys on to apps.

### The ear buds

Chosen from a design with sounds to listen to, on 2026-12-31.

Something calm plays [in the background](#the-background). Noise-cancelling ear buds in
your bag stop that, and only that: what you do still sounds, and so do your apps.

- They lie in a teal case with its lid open. **Right-click** puts them in, or takes them
  out again, with a small click. The background goes or comes back within a second and a half.
- **You see whether they are in:** then the case is empty and its light amber. Else both are
  in there, and it is green. The bag says so in words too.
- Nothing shows at the edges of your view while you wear them.
- They are still in the next time you start. A small file keeps that,
  `~/.local/state/defenestrate/buds`.

Not chosen: ear plugs in a tin, which would block your apps as well; a place on the wheel
before the tablet, which adds a notch to a way you go all day; a case that shuts, which hides
what you want to know; ear muffs at the edges of the view; a key of their own; and a settings
file, for one yes or no.

### The coffee

Chosen from a design with mock-ups on 2026-12-31.

Some things take longer than five minutes of sitting still: a long read, a talk, a build you
watch. A cup of coffee keeps you from [nodding off](#falling-asleep) for an hour.

- **The thermos** is in your bag. **Right-click** pours a cup, or tops up the one you have,
  and words say until when it works. From then on it is an hour again, never more: coffee
  that you forget about must not leave the computer unlocked all night.
- **The mug** stands at the bottom right, so that you see that nothing will lock by itself.
  Steam curls from it, in three wisps, then two from 20 minutes on, one from 38 and none from
  55, and there is less and less in it. The bag says in words until when.
- **C** throws it out of the window while you walk, mug and all, wherever you are. Like
  anything else that flies out it may [hit somebody](#sounds).
- **When it wears off** words say so, without a sound. Then the five minutes start over.
- **Whatever locks empties it:** the front door, the bed, `loginctl lock-session`, and a
  computer that is suspended. Turn back before the door is locked and you still have it.
  Nothing of it is kept for the next time you start.
- With `--sleep-after never` the thermos pours nothing, and says that you never nod off.

| Where you are | What you see of the mug |
| --- | --- |
| Walking | All of it |
| Typing in a window | As much as fits beside or below the window, so that it covers none of that. Maybe nothing |
| Over a whole screen, in your bag, or at papers on the floor | Nothing |
| With the camera or the camcorder at your eye, and on your photos | Nothing |
| On your tapes | Nothing while the camcorder is at your eye, then as you see it |
| On other displays | Nothing |
| On the porch and asleep | Nothing, and there is none left |

**It only keeps you from nodding off,** and so from being suspended for that on battery. It
does not stop the lid, Sleep in the bed or an empty battery, whose warnings come as ever.
Nested in another desktop it does nothing to that one, which may still lock itself. Nor does
it notice there that the computer is suspended, but the hour goes on meanwhile.

- The steam moves only when there are new pictures anyway, so it does not keep the computer busy.

Not chosen: a click on the mug to put it down, as there is no free mouse while you walk, and
one while you type is for the app; setting it down on the floor, which is less fun than the
window; a cup that lasts until you say so, or for as long as you choose; a light or a word in a
corner, which every desktop has; and a sound as it wears off.

### The boom mic

Chosen from a design with a mock-up to look around in, on 2026-12-31.

While any app records from a microphone, a boom mic dips into view from the top right, as
if somebody were filming you. It hangs in the world, in the light of the room.

- **A paper tag** on a string names who listens: two of them, and how many more. That is
  the name you know an app by, not what it calls itself to the sound server. For the first
  four seconds words say that M mutes.
- **The ring behind its windscreen glows red while nobody can hear you,** and the tag says
  MUTED. That is what the sound server says after it has looked, never what you asked for.
  In doubt the light is off.
- **Look at it and it hangs still,** so that you can aim at it: a click mutes, or unmutes,
  whatever is in your hands. Look away and it comes along. Turn well past it and it swings
  back to its corner, and so it does if you look near it but not at it for a second.
- **M** does the same while you walk, also while you still glide back from a window.
  **The keyboard's own microphone key** works wherever you are, and no app gets it. Where
  Super is the release key, Super+M works while you type.
- **While you type,** and with your bag or anything else in front of you, it is smaller, in
  the corner beside the window. Without room there, or over a whole screen, only its tip
  stays, with the tag for four seconds after a change. Clicks there are for the app.
- **It comes at once** and stays three seconds at least, and two after the last app has
  stopped, so that short recordings do not make it jump. It bobs as another app joins. It
  makes no sound of its own. Muting clicks like a button.
- **Muting is for every microphone** there is, also one you plug in later. Unmuting opens
  those that it muted, and those that somebody listens to. If another program mutes or
  unmutes them, that counts just as much.
- If you mute while nobody listens it peeks in for two seconds to show that. An app that
  starts to listen then finds you muted, and the light on.

| Where you are | What you see of it |
| --- | --- |
| In the room, whatever you do there | All of it |
| Over a whole screen | Its tip |
| Looking through the camera or the camcorder | All of it, in the corner |
| On the porch | All of it, but not who listens. The key only mutes, or anybody could turn it on |
| Nodding off | It goes dark with your eyelids. An app that listens does not keep you awake |
| Asleep | Nothing until the alarm clock shows. The key mutes, and it stays dark |
| On your photos, and on other displays | Nothing |
| On your tapes | A blooper: the mic is in the picture, but its tag is blank |

**What it does not see:** programs that take the sound from the hardware itself (raw ALSA)
or through JACK, and what you wire up by hand beyond one microphone for each app. Raw ALSA is
not muted either. While such a program listens, no mic and a red light both say
nothing about it.

- A program that only measures how loud it is does not count, nor one that has paused, nor
  one that records what your computer plays. Of a filter that takes out noise you see the
  app behind it.
- Nested in another desktop it is your real microphone all the same. It stays muted when
  you quit.

Not chosen: a light in a corner of the screen, which is what every desktop has; a mic on your
belt, which you would not see while you type; one that always sways, which keeps the computer
busy; a sound as it comes; taking it along only once you look past it, which leaves it behind;
and a mute of our own, which would leave the real microphone open.

### The permission slip

Chosen from a design with mock-ups, on 2027-01-01. It takes a [session of its
own](#a-session-of-its-own), where we are the one that polkit asks.

When something wants to change the system and that takes your password, **Pam** from the front
office holds out a clipboard. You only ever see her arm, in the corner of your eye on the
left. On the clipboard is a permission slip, and your password is your signature.

- **It waits until you want it.** Her pen clicks, she [clears her throat or says "excuse me"](#sounds), and words
  say who needs it. P brings it up, or Super+P while you
  type or do anything else. She comes along from room to room meanwhile, and nothing else
  changes. Only what you asked for at [the clock](#setting-the-time) comes up by itself.
- **It says what you sign:** the sentence that polkit has for it, in parts if it is long, the name of
  the action, which program it is for, in which window and room that runs, who asked on its behalf,
  and for how long it has waited. That is the name of its file, never what it calls itself.
- **Each character is a loop** of blue ink, whichever it is. Enter signs, and Pam has it checked.
  APPROVED, and she is off. VOID crosses it out, and your next key begins another.
- **Delete refuses** it for good. **Esc** wipes what you typed, and then puts the slip away: she
  goes on holding it out. So does the release key.
- **If others may sign** too, Up and Down choose whose name is under the line. A second question,
  such as a code, comes on the same line, and can be read if it is no secret. For a finger there
  is an ink pad. Whatever else the computer says is written in red.
- **You are back where you were.** The bag, the cabinet, the ladder or a whole screen is as it
  was, and the window you typed in has the keyboard again.
- After 20 seconds without a key what you typed is wiped. So it is when you go to another
  terminal.
- There are eight at most. Each that waits below is a sheet under the page, with the edge of its
  band showing: red for a permission slip, blue for an [access request](#access-requests). So you see
  how many wait, and what kind, without a word. Any more are refused, so nobody can bury you in them.

**An app cannot pretend to be her.** It can draw a clipboard in its own window, but Super+P
never reaches an app. With nobody waiting it takes you out of the window, and words say that
nobody needs your signature. If you bring up every slip with that, it is a real one.

| Where you are | What you see of it |
| --- | --- |
| In any room, whatever you hold or do there | Her arm, and words once |
| Typing in a window | As much of the clipboard as there is room for beside it, or its corner |
| Over a whole screen | Its corner |
| Going through a door, or falling | It waits until you are there |
| On the porch, asleep or nodding off | Nothing, and you hear nothing. A try that had begun ends. She is there when you are back |
| On your photos, and on other displays | Nothing |
| On your tapes | Her arm and the clipboard, with nothing written on it |

If another program does this already she has the day off, and words say so. `--agent` chooses
another, whose windows are [prompts](#prompts), or none.

Not chosen: a letter or a phone call, which hide what it is about; a slip that always comes up by
itself, where whatever you were typing could sign it; a time limit, which polkit does not have
either; and a secret sign that only you know, which nobody looks for once it is missing.

#### Access requests

Chosen from a design with mock-ups, on 2027-01-01. Also only in a session of its own.

GNOME Keyring, gcr's SSH agent and GnuPG's pinentry-gnome3 ask for passwords through the keyring's
prompter, which is us. Then those come on Pam's clipboard as well, as an **ACCESS REQUEST** with a blue
band. It waits for P as a permission slip does, and no app hears what you type on it.

- **What it says is Pam's:** "The keyring wants a password", "The SSH agent wants the passphrase of a
  key", "The keyring wants a new password, which you type twice" or "The keyring asks you a
  question". It knows them by their files, which root installed. Whatever else asks is refused,
  and words say once that Pam will not ask for a password for it.
- **What they say is theirs.** It goes on a grey note clipped to the form, "In the words of" its
  program, with their warning in red. Up and Down read on if it is long. Their tick box, such as to
  unlock it whenever you log in, is under it. Tab ticks it.
- **Enter hands it over.** A blue HANDED OVER stamp, once they have it, and she is off. Nobody says
  whether it was right: a wrong one comes back as the same request with their warning, and comes up by
  itself if you did nothing else meanwhile.
- **A new password is typed twice.** If the two are not the same it is VOID, and nobody hears of it.
- **A question has no line.** Enter says yes, and Delete says no, as Delete refuses anything else.
- Nobody tells whether somebody waits, and so a program that asks never learns whether you are there.

`--prompter none` leaves it to gcr-prompter, in a window of its own. So does another program that has it.

### The home room

Your home directory is a normal room with a bedroom built onto the back, 4.5 m
longer than any other. The front part is unchanged, and only the two window
spots on the back wall move. The furniture stays clear of every window spot and
of your view of it. Each way out means one thing: the bed is for sleeping, the
front door logs out, the key beside it locks, and the window and the red button
shut down.

- **The bed** has its headboard against the right-hand wall and a nightstand on
  each side. [Matches](#the-matches-and-the-candle) lie on one. Click the bed to lie down. Sleep and Get up hang from the ceiling, and
  the lights go down. Esc or the release key gets you up. Sleep
  [locks](#falling-asleep), and suspends the computer in a session of its own. Until
  your eyes are shut, in under a second, Esc or the release key still gets you up.
  Clicks do not, so that a double click on Sleep does not keep you awake.
- **The window** stands open, with curtains, two steps up to it and a sign.
- **The red button** is in the foyer, beside the front door. **The key** hangs on
  the door's other side.
- **The desk** stands opposite, with a chair, a lamp on the wall and
  [a monitor for every other display](#the-monitors-on-the-desk).
- **The dresser** beside it has [a camera and a camcorder](#the-camera-and-the-camcorder)
  on it, and [a candle](#the-matches-and-the-candle).
- **The rack** over the dresser holds the guns that lead to
  [workspaces](#workspaces).
- **The hatch** in the ceiling, signed Roof Access, leads to [the roof](#the-roof).
- **The steel door** beside the bed leads to [the server room](#the-server-room).
- **The foyer** is a small hall behind the room, through a wide arch. The front
  door at its end logs you out, and `../` is on its side wall. If that is a
  lift, coming down in it brings you out here.
- With no directory named, you start just inside the front door.

### The roof

Chosen from a design with mock-ups, on 2026-12-31. It is where [the antenna](#the-antenna) is.

- **The hatch** is in the ceiling at home, between two beams near the front, with a striped
  edge and the words ROOF ACCESS. Click it from anywhere in the room. It falls open, a ladder comes
  down, and you climb up. The picture goes dark for a moment as you put your head through.
- **Until then you can turn back**, with S, Esc or the release key.
- **To get down** click the open hatch or walk into it. You stand below it, looking into
  the room.
- **You cannot fall off.** There is a low wall with a railing on it all around, at every edge, and
  hopping does not get you over it. No click up there ends your session, turns the computer off
  or locks it.
- **You see all around**: hills, houses and trees far below, the sun and clouds. At night there are
  stars, a moon, lit windows and a string of bulbs along the railing.
- **Click the lawn chair to sit down.** You look around with the mouse as long as you like. A
  step, Esc or the release key gets you up.
- **Windows in your hands come along**, and you can use them. There is no wall to hang one on,
  so it stays in your hands. Thrown, it flies over the railing like out of any other window.
  One that nobody asked for goes into your bag.
- **Programs you start there** start in your home directory.
- The portal gun only fizzles, as there is no wall for a portal. [The map](#the-map) does not
  show the roof, and takes you from there to any room.
- Nod off and you wake up there. On the porch nothing tells where you were.

Not chosen: a door to a stairwell, which looks like a directory; climbing out of the home room's
window, which shuts down; jumping from the roof, for the same reason; and a place for windows up
there, as a room you cannot see from anywhere is where they get forgotten.

### The antenna

Chosen from the same design as [the roof](#the-roof). Every Wi-Fi network in reach is a hot-air
balloon in the sky. Only [a session of its own](#a-session-of-its-own) has any, as NetworkManager
knows them. In a window on your desktop the antenna droops, and the box on its mast says that it is out
of order.

- **Click the antenna to take its handles.** It turns with the mouse. The arrow keys swing it from
  one balloon to the next. S, Esc or the release key lets go, and the network stays as it is.
- **Yours hang in front**, in color, and with their names. Each one keeps its place, also while it is
  out of reach.
- **Strangers are small, grey and nameless**, and hang all around you. Point at one to read its name.
  There are 34 of them at most, the strongest, and the box says how many more it hears.
- **Bigger is stronger**, in four sizes. The box has a dial for the one you point at.
- **A padlock on the basket** means a password, and a card an account.
- **Click to connect.** A dashed line goes up, and is lit and steady once you are on. You leave the
  last network by that. If nothing comes of it the line snaps, and you hear why. It also snaps if
  you lose the network while you are up there.
- **Click empty sky to disconnect.** Straight up it is always empty. Just beside a balloon a click does
  nothing, as you may have meant it.
- **A new one with a password** sends a luggage tag down the line. You type on it and press Enter. It
  shows dots, and the letters as long as you hold Tab. If it is too short for that network, you can type on. A wrong one comes back stamped WRONG. Esc
  empties it, and then puts it away. Letting go of the antenna, locking or leaving it for a minute
  wipes it.
- **A new network is saved** only once it works, for everybody on the computer if you may do that,
  and otherwise for you. One that you have been on is asked for its password again only if the one it
  has does not work.
- **One that wants an account** only says so. Such networks have to be set up elsewhere.
- **One that wants you to sign in** on a page has a turnstile. Click it again and your browser opens
  that page.
- **The lever on the box** turns the radio off and on. Without it the antenna droops and the sky is
  empty. The box also says when a key on the computer keeps it off, or there is no Wi-Fi.
- **Names are left out of photos and tapes**, as your neighbors' say where you live. The tag is not on
  them at all.

Not chosen: kites, stars and signs for the networks; all of their names at once, which nobody could read
with forty of them; and forgetting a network, which may come later. Hidden networks, cables and VPNs are
left to other programs.

### The server room

Chosen from a design to walk around in, on 2027-01-01.

Behind the steel door beside the bed are the racks of a real server room, and in them a
server for every unit that systemd knows: the system's and your own. Each has a light that
says how the unit is. There is always something flashing in there.

In a session of its own they are the real ones, as they are right now, and you can switch them
and read their logs. In a window on your desktop there are
sixty made-up ones, such as `toaster.service`, which you can switch as you like. The floor plan and
every display say "Demonstration" there.

- **What counts as one:** everything that is loaded or installed. An alias does not, nor does a second
  name of the same device, or a name that something refers to and nobody installed. A device has
  on its label what it is, and not its path.
- **A slow systemd holds nothing up.** The door opens anyway, the racks fill up once it answers, and until
  then the floor plan says "Waiting for systemd". If it takes more than ten seconds the plan says
  "systemd does not answer", and the lights stay as they last were. It is asked again every ten seconds.

- **The rows** stand back to back and face to face on either side of an aisle. The system's are
  on the left, trimmed in blue, and yours on the right, in plum. Each row has a letter at its end.
  A computer with 590 units has 43 racks in four rows. The room grows a row at a time.
- **Racks** are 42 units high, and have servers only between your hips and your eyes. The
  rest is blank plates, vents, batteries, and patch panels whose cables do nothing. Those
  hang beside the servers and never in front of one. What is in a rack is written over it.
- **Servers** look like hardware, by kind: a service has disks, a socket has ports, a timer a
  clock. Services and mounts are two units high and all else one. Each has its name on a label,
  a small display and its buttons. The text at the bottom says how it is while you look at it.
- **Places stay put.** They are sorted by kind and name, with open places for what may
  come. What goes leaves a hole, and gets it back if it returns. A template is an empty pair of
  rails, as no such server runs, and a masked unit has barrier tape across it.

| Light | The unit |
| --- | --- |
| Flashes green | Has a program running |
| Green | Is there, but runs nothing: a job that ended well, a mounted disk, a socket |
| Orange | Is changing |
| Red and square | Has failed. Its server also sticks out of the rack by 5 cm |
| None | Is off |

- **The floor plan** hangs on a pillar just inside, two feet by one. Click it, and it grows until
  it fills the view: every rack from the front, with the servers in the colours of their lights.
  Point at a rack and a list beside it has the names. Or type a part of a name: the others fade, and
  the arrows and the wheel go through those found.
- **Click a name, or Enter,** and the plan shrinks again. That server sticks out of its rack by 12 cm
  with an orange edge, arrows on the floor lead there, and one hangs from the ceiling in front of
  it. The mark goes once you step up to it, or leave.
- **Click a server to step up to it,** as to a window. All there is to it is on its own front, and
  nothing floats in the air. Its neighbours are still around it, and a click on one takes you there. Esc
  or the release key takes you back to where you stood.
- **The display** says how it is first, and then what it is, what it uses, when it starts, what
  starts it and its file. The wheel, the arrow keys and two small buttons go through the lines.
- **The large button** turns it off, or on if it is off. **The small one** restarts it. Point at one
  and the text at the bottom says what it would do, to which unit, and how many others would come or
  go with it. There is no further question. For the first half second they do nothing, so that a
  double click that brings you there switches nothing.

| Kind | Large button | Small button |
| --- | --- | --- |
| Service, socket, timer, path | On and off | Restart |
| Target | On and off | None |
| Mount, automount, swap | On and off, which mounts and unmounts | None |
| Scope, slice | Off | None |
| Device, template, masked unit | None | None |

- **The `>_` button** shows its log on the console of its rack. Devices and templates write nothing, and
  have none.

- **It shows what systemd says,** and never only what you asked for: orange while it changes. Pam comes by
  herself with the slip for one of the system's. Yours need no signature. You can walk away
  meanwhile, and a notice says how it ended.
- **If it does not work out** the display turns amber and says why: that you were not allowed
  to, that its program ended with an error, that something it needs failed, or that systemd ended it
  as it took too long. It also says if a socket or timer will start it again.
- **A striped cover** is over the buttons of whatever your session hangs on, such as the message bus, what
  handles logins, or the disk with your files. The first click lifts it, and the display says what would
  end. The second does it. It falls shut when you step back. If nobody can tell what hangs on a unit, it
  has one too.
- **A blind plate** is in the place of a button that is not for you: where systemd says that it cannot
  be switched by hand, and for whatever would turn the computer off, put it to sleep, or end your session
  by starting. The red button and the bed are for that.
- **The console** is a drawer near the middle of each rack, which all its servers share. It slides out, the
  screen folds up, and you glide to it. Click a shut one and it shows the server that it showed last,
  or the first in the rack.
- **It follows the log,** and the bar below says so in green. Scroll up with the wheel, the arrows, Page Up
  or Home and it stands still: the bar turns amber and counts what comes in. End follows again, and so does
  scrolling to the end. Older lines come as you get near them, also from before the computer last started.
- **`/` searches.** It goes to the newest match as you type, and on through older lines if there is none.
  Enter is the end of typing, n goes to an older one and N to a newer one, and Esc ends the search.
- **Left and Right** go to the next server in the rack.
- Errors are red, warnings yellow, and what systemd itself says of the unit is blue. Long lines go on
  below. A line says when another day began, or the computer started.
- **Leaving it puts it away,** however you do. Esc or the release key takes you back to the server that
  you came from, and a click on another server takes you there.
- **The system's logs** are only for accounts that may read them, such as those in the group
  `systemd-journal`. If yours may not, the screen says so. Your own you can always read.
- **No windows hang in there,** as the walls are for racks. What you carry stays with you, and a
  terminal that you open comes to your hands.
- **The fans** of it all are [what you hear](#the-background), instead of the piano. They go on
  whatever you do in there, at the plan, at a server or at a console. Only the ear buds help.

Not chosen: racks along the walls of a room like the others, which is no server room; a list of
units on a screen; full racks, where half of the servers are at your feet; a panel that floats in front
of a server, when a server has a front; a question before each unit that you turn off; a list of names that
get a cover, as it would be wrong on the next computer; a place for each unit by its state, where nothing is twice
in the same spot; fans that fade as you look at something, as real ones do not; a real
terminal with `journalctl` and `less` on the console, which a log could tell what to do, or a shell, as T
gives you one; a screen for each server; and as their sound a
low steady hall, an old air conditioner with its compressor, or air alone.

### The monitors on the desk

Chosen from a design with mock-ups on 2026-12-31, in place of an old computer
that held one window. You look through your main display. Every other one has a
monitor on the desk at home, in its display's shape. From left to right they are in the
order the computer lists them, or you plug them in. With only one display the desk is bare.

- **A monitor is a little window**, with a cream frame and a sill, on a wooden
  foot. While it is empty it looks out on the lawn, and so does its display. The
  next one along looks further along.
- **What you put on it fills it**, and the real display too, at that display's
  size and scale. Taken off, the window gets its usual size back. An app that will
  not be that size sits in the middle, with the lawn around it.
- With a window in your hands, aim at a monitor and press E or click. The frame
  counts too, and a card from the Rolodex can go there before its app is ready.
  Another window swaps places with the first, which comes to your hands.
- **Click it to sit down.** You glide to the chair and face that monitor, and the
  window has the keyboard. The release key gets you up again. Shift+click types
  from where you stand.
- E takes the window off, and Q throws it out. If the app has a question, that
  comes up on the monitor.
- **The display shows just what its monitor shows**, with the window's menus and
  dialogs. While you type in it there is a thin orange line around it, and the
  mouse. Input only ever goes through the main view, and so do captions, the
  beeper and what you hold.
- The window stays there and goes on while you are elsewhere. Go to window takes
  you behind the chair, facing it.
- **Unplugged,** a display's monitor goes, and its window is in your bag. A caption
  says so. If you were typing in it you stand up first. A display that changes its
  size or scale takes its window along half a second later.
- **Room for six:** up to three stand in a row, four are two rows of two, and more
  are rows of three. The upper row looks at the sky. All are to one scale. Any
  more displays only show the lawn, which a caption says once.
- **When you lock or log out** every other display goes plain dark at once, the
  same whatever is on it, until you are back in. As you nod off they dim with your
  eyelids, and are plain dark once you sleep. What was unplugged meanwhile you
  hear then. When you shut down they go with the lights.
- Nested in another desktop, `--monitors 3` opens two more windows that stand in
  for displays, and `--monitors all` fills each other monitor there. Closing one
  unplugs it.

The main display is number 1, so the first monitor is Display 2.

Not chosen: bulky old screens, or plain dark ones; a window of the usual size with
the lawn around it, which leaves most of a large display unused; walking the mouse
off the edge onto another display, when it moves your head everywhere else; and
sending a window to a display from another room.

### Workspaces

Chosen from a mock-up on 2026-12-31. A workspace is a room that is not a
directory, for windows that go together wherever their files are. There are five,
numbered and coloured: 1 yellow, 2 green, 3 blue, 4 red and 5 slate.

**The rack** at home has a row for each, with its number, its gun, and a lit pane
for every window that hangs there.

- Click a row to take its gun. Click it again to put the gun back, also from your
  bag. That closes nothing: the workspace and its windows stay as they are.
- With a window in your hands a click still hangs that.

**The gun** has its number on a plate that faces you, and on both sides. It works
like the one that leads home, and its portal is the same swirl in its own colour,
with the number in it.

- Only one portal is open at a time, whichever gun shot it.
- It works at home, but not in the foyer, and from one workspace into another. In
  its own workspace it only fizzles.

**The room** is as large as any other and has ten spots for windows. The rug and
the skirting have the gun's colour, and the rug has the number. It has the real
window to throw things out of, but no doors, cabinet, trash can or copier.

- **The way out** is a portal in the back wall that is always there. It leads to
  the last directory you were in, to where you left it, also if you went through
  other workspaces since. If that directory is gone, it leads to the nearest one
  above it, and the text says so.
- Programs you start there start in your home directory.
- Windows there keep running, and the texts call the room "workspace 2". Go to
  window takes you there without the gun.
- Nothing about a workspace is written to disk. It lasts until you quit.

Not chosen: a rack in the foyer, whose walls have no room for it, or in every
room, which would make the guns pointless; letters instead of numbers, since A, D
and E already do something while you walk; one gun with a dial, which is tidier
but no rack of guns; a bigger room, which puts windows further away than you can
read; and two rows of small windows, for which the ceiling is too low.

### Leaving: lock or log out

Chosen from a fifth mock-up, on 2026-12-30.

Both take you out to the porch, where you see your own front door shut and a
light behind its frosted glass. **Light on means your apps are still running.**

- **The key** hangs on a hook beside the door. Click it and it locks the door
  behind you, which takes two seconds. Until then Esc or the release key takes
  you back in without a password. S does not, since a password may start with it.
  Typing ends the wait and counts. Nothing is closed.
- The key is blank. Each character of your password cuts a tooth. Enter puts it
  in the lock, where it turns, and the door opens. A wrong one rattles and comes
  out blank. Esc starts over. While PAM thinks about it the key waits in the lock, and
  nothing you type counts. Typing ends the rattle and counts.
- Leave it half typed for twenty seconds and the key is blank again.
- Unlocked, you stand just inside the front door, with whatever you held still in
  your hands. If you turn back you are where you were.
- **The door** logs out, clicked or walked into. The key locks it behind you,
  which takes two seconds. S, Esc or the release key stops it, and you go back
  in. After that every app is asked to close, and the light goes off when the
  last one has. The picture fades to daylight and Defenestrate quits.
- An app that does not close, say because of unsaved work, keeps you in and is
  named along with its room.

The porch gives nothing away:

- The room and its windows are not drawn at all. The glow is always the same.
- The first picture after locking is plain dark. Only then does the porch appear.
- The teeth have the same depths whatever you type. There is room for ten, so
  nobody can count a longer password.
- There is no way to log out from it, or a passer-by could close your work.

**The lock is real in a session of its own**, and opens for your password. Chosen from a
design with mock-ups on 2026-12-31. In a window it only pretends: any character opens
it, and the screen says so, to keep people from typing a real password.

- PAM checks it, and also decides how long a wrong one takes and when there have been
  too many. What it says about that, the porch says.
- If nothing can be checked it stays locked and names Ctrl+Alt+F3, which is another
  terminal. If there is no PAM service for Defenestrate at all, the lock pretends and
  says why.
- Caps Lock is mentioned, and the keyboard layout if you have several.
- Dead keys and Compose work. A tooth is a whole character.
- An account without a password is locked too, and has none to open it with. The power
  button is the way out.
- **Two ways around it stay open.** Ctrl+Alt+F1 to F12 show other terminals, as they are
  the way out if PAM breaks: log out there. And if you started from a terminal, a crash
  leaves that open, which the porch says. From the login screen a crash ends there.

Not chosen: refusing to lock when started from a terminal; asking for a fingerprint; and
counting wrong tries ourselves.

Not chosen: a shortcut that locks from any room, which there was until
2026-12-31: the bed and [nodding off](#falling-asleep) do that now;
signs that hang down when you click the door, which take two clicks
for either; dots on a card, which is a text box on a door; and a blurred room
behind the glass, which could show what is on your screen.

### Falling asleep

Chosen from a design with mock-ups on 2026-12-31. Walk away and you nod off, which
locks. So does choosing Sleep in the bed at home.

- **After five minutes** without touching anything your eyes sink, three times and
  lower each time, over twelve seconds. In between they jerk up again. From the
  second time on, words say that you are nodding off. The moment they are shut it
  is locked. Until then it is not.
- **Anything jars you awake:** a key, a click, the wheel or the mouse, on any
  display. That does nothing else, and no app hears of it.
- **An app that asks to keep the screen on**, as video players do, keeps you awake
  while its window is in your room, in your hands, on a raised tablet or on a
  display. One in your bag or in another room does not. When it stops, the five
  minutes start over.
- **[A cup of coffee](#the-coffee)** keeps you awake for an hour, whatever your apps do.
- Notifications do not keep you awake, nor do files being copied. On the way
  through a door, in a lift or on the porch you do not nod off.
- Nested in another desktop the time only runs while one of Defenestrate's windows
  has that desktop's keyboard. In the background it never locks.
- `--sleep-after 10m` changes the time, and `--sleep-after never` turns it off.

**Asleep** it is dark, on every display. Touch anything and a wind-up alarm clock
comes out of the dark, with the real time. After twenty seconds alone it goes
again, with what you typed.

- Each character winds its key half a turn, and the hammer is cocked once there is
  one. Enter rings it. Backspace winds back, and Esc starts over.
- The first character counts, even in the dark. Only Space and Enter then do no
  more than bring up the clock, as people press those to wake a screen.
- A wrong password only clunks, and you snore again. You can type the next at once.
- After half a turn the key looks as before, and turns that come too fast run
  together. So no picture says how much you typed. Winding makes no sound.
- As on the porch nothing of the room shows, no app gets keys, clicks or leave to
  draw, there is no way to log out, and only
  [your password](#leaving-lock-or-log-out) rings it. In a window anything does.
- `loginctl lock-session` puts you to sleep at once, wherever you are, unless you are
  locked out already.

**The computer sleeps too** in a session of its own. Chosen from a design on
2026-12-31. Elsewhere it never does.

- After Sleep in the bed it is suspended once you have snored twice, about four seconds
  into the dark. Touch something before that and it waits until the clock has gone.
- After nodding off it is suspended 15 minutes later, but only on battery. Plugged in, a
  build or somebody logged in from elsewhere may be why you left it alone.
  `--suspend-after 30m` changes the time, and `never` turns it off.
- Files on their way hold it off, and so does a program that asked for the computer to
  stay on. If it does not sleep, the clock says why before anything else.
- Whoever suspends it, also the lid, it is dark here first, on every display. One that
  does not go dark within four seconds is switched off. A door that was being
  unlocked is locked again. Logging out or shutting down is called off.
- When it wakes up the clock is there already, and rings for your password.

Not chosen: suspending as soon as you nod off, when five minutes may be reading; and
getting up without the clock, which is the lock.

**Waking up**, your eyes open in bed. You sit up and blink, and then you are where
you nodded off, down to the window you typed in or held. If you were lying in the
bed at home, you stand beside it instead, facing away from it.

Not chosen: counting sheep, one for each character, which counts the password for
everyone to see; a countdown in words, which is a dialog in disguise; one slow
fade, which looks like a monitor saving power; and snoring all night.

### Shutting down

Chosen from a fourth mock-up, on 2026-12-30.

- **Defenestrate yourself.** Click the home room's window and you climb up to it. Click again and you jump, past the
  floors below, towards a mattress on the lawn. The picture closes in a circle
  before you land.
- **The big red button** is the plain way, on the knob side of the front door
  like a light switch. Click to lift its cover, and again to press it. The
  lights go out in three steps, and the button glows last.
- The first click is always safe, and waits as long as you like. S, Esc or the
  release key takes you back from the window. The cover falls shut if you step
  back or look away. A double click counts as one, and walking into either does
  nothing.
- With a window in your hands, a click throws that out instead, as anywhere. One
  in your bag stays there while you jump. Other rooms' windows are shut, without
  steps or a sign, and with nothing in your hands to throw out they do nothing.
- In a window on another desktop it only pretends. Your apps stay open, and after a
  moment of black you wake up in bed.

**In a session of its own it turns the computer off.** Chosen from a design on
2026-12-31.

- The first click also finds out whether the computer may be turned off. The words say
  that it is the computer, who else is logged in, and which photos and tapes are not
  saved. A tape that still runs is one of those.
- The second click asks every app to close, before you fall or the lights go out. Until
  then you stay on the sill, or the button stays in. Then the picture stays black.
- An app that does not close within four seconds, or has a question, keeps you in and is
  named along with its room. So does a file on its way.
- An app that has hung keeps you in once. Try again and it is left behind. One that still
  answers us never is, as it may be asking about your work. One that comes back in
  between gets another warning.
- Esc or the release key stops it until the picture has been black for a moment. If you
  were falling already, it was only a dream. Your apps have closed by then.
- If a window opens while the picture goes dark, say to ask about your work, you wake up in
  bed and are told.
- Closing the lid before the computer was told to turn off calls it off, too.
- If the computer may not be turned off, the second click only says why, such as the
  program that wants it on, and no app closes. If it refuses later, or is still on after
  30 seconds, you wake up in bed and are told.

Not chosen: a third click, as Esc helps with the same mistake; falling while apps close,
since one may yet keep you in; and a button to restart, for now.

Not chosen: a giant plug to pull out of the wall, which promises a power cut
when this must wait for unsaved work; jumping from every room, since those are
where you throw things out; and a sign over the bed, seen only by lying down.

### The camera and the camcorder

Chosen from a mock-up on 2026-12-31.

Both stand on the dresser at home, below the rack, and stay there if you want
neither. Click one to take it, and its empty place to put it back, also out of
your bag. They are back there each time you start.

- **Right-click** raises the one you hold to your eye, and lowers it again. Esc,
  the release key and everything else you turn to lower it too. You can walk, look
  around and go through doors with it raised, but not click anything in the room.
- **The camera** takes a picture with a click. The shutter clacks, the finder is
  black for a moment, and the motor pushes a photo out into your bag. It comes up
  over three seconds. You see bright lines in the finder, which are not on the
  photo.
- **The camcorder** starts a tape with a click, and stops it with the next. It
  shows what old ones did: a red dot that blinks, REC, SP, a counter, a battery,
  the time and the date. That is in the video too. Before the tape runs it says
  STBY. The battery is [the computer's own](#the-battery).
- **What they see** is the world: with the camera or the camcorder at your eye not
  your hands, your bag, the beeper or the Walkman, and never the crosshair or the
  words at the bottom. [The boom mic](#the-boom-mic) gets into tapes, with nothing on its
  tag, but on no photo.
- **A tape goes on** when you lower the camcorder or put it in your bag, and films
  what you see. A red dot and a counter at the top left of the screen remind you,
  and are not in the video. It stops when you click again, put the camcorder back
  on the dresser, go out on the porch or fall asleep, and by itself when the disk
  is almost full. It drops into your bag, wound up.
- **On the porch** and asleep nothing is filmed, and your eyelids never are. The last
  picture is from before you left. If you turn back it does not go on by itself,
  and says so.
- A tape has the sounds of the world, and none of your apps or your microphone. It has the
  background as you hear it, so none with your ear buds in.

Photos and tapes are yours only for now:

| With one in your hands | Result |
| --- | --- |
| Click a cabinet | It becomes a file there, and the next one comes to your hands |
| Click the real window, or press Q | It is gone |
| Click the trash can or the copier | Nothing: those are for files |
| Log out | It is gone. The front door says how many are not saved |
| Right-click or G | You hold it up, with a button to [add it to the clipboard](#adding-what-you-hold). A tape has one to play it too, as does a second right-click |

- The files are called `Photo 2026-12-31 14.17.05.png` and
  `Tape 2026-12-31 14.17.05.mp4`. Where that is taken they become `(copy)`.
- A photo is saved as you saw it, at full size and without its white edge.
- If one cannot be saved, that is said in words and it stays with you.
- Workspaces have no cabinet. Take it to a room that has.

Not chosen: saving everything to Pictures and Videos, which fills them up unasked;
number keys, which mean the same thing for everyone; a video that looks worn,
which nobody can undo; stopping the tape as you lower the camcorder, when you need
your hands to show something; and asking before you throw one out, or before
logging out.

### A session of its own

`defenestrate --session` runs without a desktop around it, from a virtual terminal or
picked on the login screen.
Everything looks and works the same, except:

- The mouse is always yours to look around with, as there is nothing to give it back to.
- Super is the release key.
- Ctrl+Alt+F1 to F12 show another terminal. The world stands still until you are back,
  and you do not nod off meanwhile.
- The volume keys are ours, as there is no desktop to take them.
- Ctrl+Alt+Backspace quits at once, without asking your apps, unless you are locked
  out. It is for when something is wrong. The way to leave is still the front door.
- Every display that is plugged in has a monitor on the desk at home. If the one you
  look through goes, you look through another until it is back. What was on that is in
  your bag.
- [Shutting down](#shutting-down) turns the computer off, and
  [the bed](#falling-asleep) suspends it.
- Pam has [slips for you to sign](#the-permission-slip) when something takes your password.
- Apps use your D-Bus bus, as in any desktop. An app that asks for a file gets a file
  picker, which hangs on its window or [comes to your hands](#prompts), and passwords come from your
  keyring. What belongs to your other desktops, such as their bar and their lock, does
  not start in here.
- If another desktop of yours is running on another terminal, that keeps the bus. Apps
  then get one of their own, as in a window, and a line of text says so. If only another
  program shows notifications, a line names it, and the beeper takes over when it ends.
- [The lock](#leaving-lock-or-log-out) is real, also after a suspend.
- Started from the login screen, leaving brings that back, however you leave. So does a
  start that fails, and the log says why.

### The filing cabinet

Click it and the drawer slides open, about 15 folders at a time. The full name
of the folder you point at shows at the bottom of the screen.

Clicking one takes the folder out and opens it in front of you, with the file's
kind, size, when it changed, what you may do with it, and its owner if that is not
you. Then:

- **Left click** opens the file in its usual application and closes the drawer.
- **Right-click** puts the file in your bag. From there it can go [on your
  clipboard](#adding-what-you-hold). A red OUT card stands in its place.
  Click that to return it.
- **Esc**, or a click beside the folder, puts it back.

### Moving, copying and trashing files

Chosen from a mock-up on 2026-12-31. You do it by hand, and nothing changes on
disk until you let go of the file.

| With a file in your hands, click | Result |
| --- | --- |
| Another room's cabinet | The file moves there |
| Its own cabinet | It goes back, and nothing happened |
| The trash can | It goes to the trash that your file manager also shows |
| The copier | The original goes back, and you hold a copy |
| Any cabinet, with a copy | A copy appears there |
| The trash can, with a copy | You no longer have the copy. The original stays |

- The trash can and the copier stand under the far end of the window, in the same
  place in every room with a cabinet.
- A folder in your hands says where it is from. A copy is white, with a blue tab.
- Right-click or G opens the folder of the file you hold, with a button to put it back, or to
  discard a copy. A second one does the same. Right-click does so in the open bag too.
- After a drop, the next file from your bag comes to your hands.
- Nothing is ever overwritten. Where the name is taken, a move is refused and the
  file stays with you. A copy becomes `name (copy).ext`.
- Whatever goes wrong is said in words, and the file stays with you. That
  includes a file that another program replaced since you took it.
- A big file takes a while, and its folder fills up as it goes. You can walk on
  meanwhile, and right-click stops it. Logging out waits for it.
- A symlink moves or goes to the trash itself. A copy is of what it leads to, so
  a broken one cannot be copied.
- Quitting forgets the files in your bag, which are then where they always were.

Not chosen: asking before every drop, since a move can be moved back and what
is in the trash can be restored; a move that replaces what is there; deleting a
file for good without the trash; and directories, which are rooms.

### Emptying and exploring the trash

Chosen from a mock-up on 2026-12-31. The can holds all of your trash: from every
disk, whichever program put it there, and directories too. The more there is, the
fuller it looks.

| At the trash can | Result |
| --- | --- |
| Click | You squat and tip it out on the floor |
| E | You pick it up |
| Click, with a file in your hands | The file goes in |
| Click, with a lit match in your hand | [It all burns](#the-matches-and-the-candle) |

**Shaking it out of the window** empties it for good, with no further question.

- Picking it up is harmless, and the bottom of the screen says how much is in it.
  While you carry it only a click on the window deletes anything.
- Esc, E, right-click, the wheel, the bag or stepping away puts it back. Q, which
  throws windows out, does nothing.
- You lean out, crumpled paper falls, and the empty can goes back to its spot.
- What goes is what was in it when you picked it up. Whatever lands in the trash
  after that stays.

**On the floor** everything lies in a messy pile, differently each time. Beyond
500 things only the newest come out.

- What you point at comes to the front, with its name. Click it to flatten it.
- Space, or the button at the bottom, jiggles the pile. The wheel goes through
  all of it, also what is buried, and Enter flattens.
- The flattened paper says where the file was, when it was trashed, what it is
  and how large.
- **Dismiss**, Esc or a click beside it crumples it again. Nothing happens to the
  file.
- **Restore** puts it back where it was. If the name is taken, the directory is
  gone or the disk is not there, the paper says so and stays.
- **Delete forever** makes you stand up and toss that one out of the window. Then
  you squat down again.
- The buttons do nothing for the first half second, so that no double click
  deletes anything.
- Esc, or a click on the can, puts everything back in it and you stand up.

Something that cannot be deleted stays in the trash, and you hear why. Logging
out waits until the trash is empty. The porch shows nothing of all this.

Not chosen: papers in tidy rows with pages and a search, which is easier to use
but no fun, for a trash that is seldom looked at; a question before deleting,
since the window and the button are clear enough; and choosing several at once.

### The matches and the candle

Chosen from a mock-up on 2026-12-31.

A box of matches lies on the nightstand at home, the one you see as you come in. It is
larger than life, so that you can find it. Click it to take it, and its empty place to put
it back, also out of your bag. It is back there each time you start, and never runs out.

| With the box in hand | No match lit | One burns |
| --- | --- | --- |
| Click the trash can | Strikes one | Drops it in, which burns the trash |
| Click the candle | Strikes one, or blows the candle out | Lights it, or blows it out |
| Click a door, a window, the cabinet or anything else | As ever | As ever |
| Click nothing at all | Strikes one | Nothing |
| Right-click or G | Strikes one | Shakes it out |
| Esc | Nothing | Shakes it out |
| Q | Throws a window out, as ever | Nothing |

- **A match** burns for ten seconds, and is smaller for the last two. It stays lit as you
  walk, run, hop and go through doors. Whatever else needs your hands or your eyes puts it
  out first, and so does the porch.
- It cannot leave your hand for the first 0.6 s, so that no double click burns anything.
- **The trash** burns for good, with no further question. Before you click, the bottom of
  the screen says how much is in the can. What goes is what was in it when you let go.
- The flames last six seconds, however much there is, and are higher for more. You can walk
  about meanwhile. If you go, you miss the rest, but the trash is deleted all the same
  and you hear what came of it.
- Until they are out the can takes no click, no E, no file and no other match, and says that
  it is on fire. So no file seems to burn that does not. Then you read what came of it.
- After dark the fire lights the floor, the wall and the ceiling. Nothing you read flickers.
- **An empty can** burns nothing: the match flares in it and dies. While the trash is being
  emptied, or nobody has looked through it yet, you keep the match and hear why.
- **The can stays scorched** in that room until you quit.
- **The smoke alarm** is on the ceiling of every room with a can. It goes off three times,
  and once more when all is quiet. Its light is only on while it chirps. A match or the
  candle does not bother it.
- **The candle** is a wax cactus in a pot, in front of the picture on the dresser. It does
  nothing but look nice. A click blows it out, whatever you hold but a window or the trash
  can. It burns until you do that or quit, also while you are elsewhere or asleep, and goes out with the last light when you
  shut down. After dark a warm pool of light lies around it.
- It flickers whenever you can see it. Out of sight it costs nothing.
- Photos and tapes show the fire, the alarm and the candle. On photos there is never the
  box or the match in your hand.
- The porch shows and says nothing of all this.

Not chosen: a match that burns until you drop it, or that burns your fingers; lighting one
from the candle; flames that spread, or that last until all is deleted, which can take
minutes; standing still to watch; a fire extinguisher; an alarm with a button, or in
workspaces, which have no can; a real alarm's loudness; remembering the candle for the next
start, when nobody leaves one burning; and a brass saucer, a jar, a wine bottle, a pillar or
three arms for the candle.

## Visual style: cozy low-poly office

Warm wood, flat-shaded shapes, and daylight or [lamplight](#day-and-night). It was chosen
because:

- The walls are plain, so nothing competes with window text.
- It needs no texture artwork.
- An office suits a joke about throwing windows out of a building.

**Cost:** medium among the styles considered. Beyond drawing flat rectangles
and app windows, it needs one light, flat shading, perhaps baked shadows, and a
small set of props. The main risk is that rooms look bare until there are enough
props.

Styles not chosen:

- **Blueprint** (ink lines on paper): cheapest, but can feel empty. It uses the
  same geometry, so it could be a stepping stone to the cozy look.
- **90s workstation** (the Jurassic Park file browser): cheap, but without walls
  a directory feels less like a room.
- **90s shooter** (pixel textures): similar cost, but needs a full set of
  textures, and busy walls compete with window text.
- **Night tower** (glass and city lights): most expensive, and looks poor until
  most of its lighting works.

## Windows

### Focus

While you walk, the keyboard moves you. Once a window is selected, every key
goes to the app except the release key, the keyboard's volume and microphone keys, and
Super+F, Super+M and Super+P where that is Super.

| Action | Result |
| --- | --- |
| Aim at a window | Dashed outline; keys still walk |
| Click | The camera glides square to the window (the default) |
| Shift+click | The camera stays where it is and you type from there |
| Tap Super, or Right Ctrl when nested | Releases the window; after a snap, the camera returns to where you stood |
| F, aiming at a window or just after releasing one | It [fills the screen](#fullscreen) |
| Super+F while you type, if Super is the release key | The same, and back |

- A solid outline marks the window that has the keyboard.
- Esc does not release, because vim and most dialogs need it.
- Nested in another desktop, that desktop may take Super first, hence Right
  Ctrl. Tapped again while walking, it gives the mouse back.
- Snapping stops where one window pixel covers one screen pixel, so text is as
  sharp and as large as on a normal desktop.

### Readable text

Chosen from a design with mock-ups to scale, on 2026-12-31.

Every app is told the same size for its windows: two thirds of the real display's
width and height, in the pixels apps count in. That is 1280×720 on a 1920×1080
monitor, and 1704×960 on one of 3840×2160 at a scale of 1.5. We scale the picture
to wherever it is shown, so hanging a window elsewhere never makes its app lay
itself out again. The exceptions are a window on
[a display of its own](#the-monitors-on-the-desk) and one that is
[fullscreen](#fullscreen), which fill theirs. Dialogs and prompts choose their own size.

- **The real display** is the monitor Defenestrate is on, also when it runs in a
  window there. Making that window smaller changes nothing for apps. Moving it to
  a monitor of another size does, half a second later. A monitor on its side
  counts as if it were not, since we are not told.
- **The shape** is that of the display, but no wider than 2:1 and no taller than
  a square.
- **Spots on a wall** are the most a window may take up. One that chose to be
  smaller hangs smaller, at the same scale. One that insists on being larger is
  made to fit.
- **Snapping** stops where text is as large as on a normal desktop, so a window
  covers two thirds of the screen. If it does not fit the view, you stand back
  until all of it does, and its app draws smaller letters rather than soft ones.

How far away text is as large as on a desktop does not depend on the display, if
Defenestrate fills it: 0.83 times the width of the window on the wall. For 14 px
text in the main window, which is 3.4 m wide:

| Distance | Looks like |
| --- | --- |
| 9.4 m, from the entrance | about 4 px: you can tell which window it is |
| 5 m, mid-room | about 8 px: legible, not comfortable to read |
| 2.8 m, snapped | 14 px: same as a normal desktop |

So you snap or walk up to a window to read it. That is the price of apps having
room to work in: before, they had 660×420 in the main spot and less in others.

Not chosen: half of the display, which is easier to read from afar but holds
less; three quarters or all of it; snapping until the window fills the
screen, which leaves no room for the bag and the beeper; keeping text its size
when a window does not fit, with the view following the mouse; and two equal
windows or one big one on the front wall, instead of a main and a side one.

### Fullscreen

Chosen from a design with mock-ups on 2026-12-31. A window can fill the whole screen,
because you or its app asked for that.

- **You walk right up to it.** The camera glides on until the window covers the picture,
  one of its pixels to one of the screen's. Once you are there, all around it is black.
  There is no frame and no outline.
- **F** does it, for the window you aim at. From one you type in, tap the release key and
  then F, also while you still glide back. Where Super is the release key, Super+F does it
  in one go and undoes it.
- **The release key** takes you straight back to where you stood. If the app ends it, as a
  browser does on Esc, you are in front of its window and still type in it.
- **A caption says so** for three seconds, every time. An app that fills the screen can look
  like anything, also like the lock.
- **The app hears** that it is fullscreen, and the size of the screen. One that will not be
  that size sits in the middle. If it hides the mouse, as a video does, ours goes too.
- **Menus and dialogs** open in front of it as at the desk, and do not end it.
- **Only some things show over it:** the Walkman's strip when you press a volume key, a
  critical message for ten seconds, the counter of a tape that runs, the tip of
  [the boom mic](#the-boom-mic), captions and your eyelids. Other messages beep, and
  the beeper comes up once for all of them when you are out. Your [coffee](#the-coffee) still
  works, and words say when it has worn off. A new window goes into
  the bag unseen, and a caption names it.
- **Locking and sleep** hide it like everything else. Then it fills the screen again.
- It ends when the window closes, or when the main display becomes another.

| Where the window is that asks for it | What its app gets |
| --- | --- |
| You type in it, or in a dialog of it | The screen |
| On a wall, in your hands or in the bag | Nothing yet. It gets the screen once it hangs and you click it |
| On a monitor on the desk | It fills that display already, and now hears that it is fullscreen |
| On the tablet | Nothing |

Nested in another desktop it fills Defenestrate's window and follows its size. To
fill the monitor, make that window fullscreen with the desktop's own key.

Not chosen: Right Ctrl+F, which is Find for the right hand; F11, which belongs to apps;
releasing to the usual view first, which takes two taps to get free of something that covers
everything; every message, or none, which hides an empty battery; an app that takes
the screen while you are busy elsewhere; and making Defenestrate's own window fullscreen
too, which rearranges the desktop around it.

### Staying, carrying and closing

- A window stays in the room where you hang it. A new terminal starts in the
  directory of the room you are in, or in a workspace, in your home directory.
- E picks up the window you aim at. You hold it low on the right, turned in
  towards you, and it swings with your arms as you walk. It keeps running, and
  comes with you through doors. A dashed outline shows the free spot it would go
  in, and E or a click hangs it there.
- When every spot is taken, a window hangs in front of the one you look at. Once
  either goes, the other is back on the wall.
- Q throws out the window you carry or aim at. So does clicking the room's real
  window with one in your hands.
- Closing a window throws it out of the room's real window, so every room has
  one. The app gets a normal close request first, so it can ask about unsaved
  work. If it does, the window goes back on the wall with the question in front.
- A window whose app closes by itself flies out too, also from your bag.
- What you throw is a solid thing. A window or a card is a glazed wooden frame with
  plywood and a wire on its back, a photo is stiff paper, and a tape is a box. It
  turns head over heels, gets small enough for the opening on the way, and keeps that
  size. Outside it falls to the lawn, just as you hear the crash. A photo flutters.
- The real window is shut in every room but your home. Its two halves swing out for
  what flies out, and shut behind it.
- Your view stays yours meanwhile. There are no speed lines and no shards: only a glint
  on the glass.

### Menus and dialogs

- Menus may spill over the frame and onto the wall, but not into the floor.
- A dialog hangs just in front of its window, in a frame of its own. It takes
  the keyboard only if its window had it, and gives it back on closing. Click
  either one to switch. Your view never jumps to a dialog of another window.
- Its window may be another app's, and it may say so only after it opened. Then it leaves
  your bag or your hands for that window.
- A question that belongs to no window is a [prompt](#prompts).
- A dialog chooses its own size. Its text is as large as that of its window,
  unless it has to be made smaller to fit the spot.

## Sounds

Chosen from a page of candidates to listen to, on 2026-12-31.

What you do in the world makes a sound, quietly. They are old Hollywood
recordings, some voices from elsewhere, and a few made for this.

| Moment | What you hear |
| --- | --- |
| A foot lands | Leather soles, never the same one twice in a row |
| You hop | A short grunt, and a thud as you land |
| Doors | A light wooden one opens, and shuts behind you |
| A door that stays shut, a boarded portal, a stop you cannot reach | The rattle of a locked door |
| A portal | A falling tone, and air |
| The lift | Its motor while the car moves, then the panel and a bell |
| The cabinet | Its drawer, and paper for the folders |
| The copier | A click, an old office machine, and the sheet |
| Throwing a file away | A crumple, and the can as it lands |
| The trash can | Metal, with a rush of paper when you tip it out, and clanks when you shake it out |
| Papers on the floor | Flattening, crumpling, and a rustle for a jiggle |
| Windows | Wood as you pick one up, and a click into a hook as it hangs |
| Anything that flies out of the window | A whoosh, and a far-off crash two seconds later |
| The same, one time in five | A whoosh, a thud, and somebody down there who yells |
| The bag | Canvas, and a thump for what falls in |
| The portal gun | A ray gun of the fifties, or a sputter if there is no room |
| The rack and the dresser at home | Wood as you take something, and a hook as you put it back |
| The matchbox | Matches rattling in cardboard |
| Striking a match, and one or the candle going out | A scratch, and a puff |
| A match in an empty can | A short fizz |
| The trash on fire | A whoomp, and six seconds of crackling |
| The smoke alarm | Three rounds of three electronic chirps, as loud as the beeper, and one more when all is quiet |
| The camera | A shutter, and the motor that pushes the photo out |
| The camcorder | The keys of a tape recorder, with a beep as it starts and two as it stops |
| The Rolodex | Cards flicking past, and one pulled out |
| The clipboard | A soft rustle for each copy, and a page that turns |
| Buttons, the volume, muting the microphone, a window going on a monitor, and typing on the lift's board or in the Rolodex | Small metal clicks |
| The thermos | Coffee running into a mug |
| The clock on the wall | A wooden ladder and your feet on its rungs, a click for the plug, and a tick once it is set |
| The same clock, if it will not be set | A ratchet that whirls and slows down, and a clunk |
| Falling off the ladder in your sleep | A great clatter |
| The hatch to the roof | It creaks, then the ladder and your feet, and a clunk as it falls shut |
| The lawn chair | Canvas, and a small creak of its frame |
| Turning the antenna | A squeaky wheel, about every 30 degrees, never the same one twice in a row |
| Holding the antenna | A radio that hisses softly. Near a balloon it clears, and a tone comes through |
| Connecting | A zipper and a card for the tag, a stamp if it comes back wrong, and two rising tones once you are on |
| Disconnecting | A plug, and a breath of hiss |
| The line to a balloon snaps | The twang of a thin wire |
| The lever on the antenna's box | A ratchet, and a heavy click |
| The permission slip | A pen as somebody needs your signature, paper as it comes up, and a stamp |
| Pam | After the pen "ahem", a throat being cleared or "excuse me", never the same one twice in a row. After VOID a "hm", and as you refuse "oh dear" |
| The bed | Its springs, as you lie down and as you get up |
| Falling asleep | The springs of the bed and a rustle of blankets, then two snores in the dark |
| Waking up | A wind-up alarm clock, and the springs as you get up. In your own bed, or after shutting down, a yawn |
| The alarm clock, if that does not wake you | A clunk, and a snore |
| The red button | Its cover, a heavy click, and a light switch for each light |
| The key | Into the lock, the bolt, or a rattle if it does not turn |
| Jumping out of the window | The Wilhelm scream, wind, and a mattress |

- What you hold or do yourself is always as loud. Things in the room are at full
  up to 1.5 m away, half at 4 m and a quarter at 8 m.
- **On the porch** you hear only the lock, the front door, leaves and birds, and **asleep** only
  yourself, also as you fall off a ladder, and the clock. Whatever sounded in the room stops as you lock. Typing is silent, since the number of keys and
  their rhythm would tell a bystander something.
- Typing in an app is silent, as is stepping up to a window and back, menus and
  dialogs. You do those all day.
- **Somebody is hit** by one in five of all things that fly out of any window, whether you
  threw them or they closed by themselves. Then nobody is for 20 seconds, so that
  closing everything at once does not gather a crowd. There are five yells, from "Ouch!"
  to "Get off my lawn, you punk kids!", and never the same one twice in a row. What goes
  by itself far from you is quieter, yell and all, and locking cuts a yell off. Jumping
  out yourself hits nobody.
- **Pam speaks up once** for each time that words tell of her, also if several slips came together, and never
  again while they wait. She says nothing of what comes up by itself, such as a password that the
  keyring asks for again, nor of another slip while you have one in front of you: then only the pen
  clicks. A right signature gets the stamp and no word. She never talks over herself. A tape has what you heard.
- `--yells 100` has every throw hit somebody, unless the last one is still yelling, and
  `--yells 0` none. With a number of your own there are no 20 seconds.
- `--no-sound` turns all of it off, and `--no-beep` only the beeper. Neither changes what
  [the Walkman](#the-walkman) does. A mixer shows it as one stream, for anything finer.

- **The antenna's radio** plays only while you hold the antenna and its lever is up, in your ear
  buds too, as it is something you do. It is the same for every network. A tape has it as well.

The sounds of the roof and the antenna were chosen from a page of their own, on 2027-01-02, and so was
Pam's voice. Hers is three women who read books aloud, and one cleared throat.

Not chosen: left and right, or real 3D audio,
as you face nearly everything you use; a volume for the world alone, which any mixer
has; a click for every key in an app, which would lag behind your real
keyboard; heavier doors; a hum for the lift; a cork's pop for the hop; and
electronic ticks for buttons; yells about what you threw, as no free recording
has any; "Oi!", "Hey! Hey!" and "Oh my God!" from below; and the crash as well when
somebody is hit; and on the roof a radio with real static, whose crackle repeats, falling tones for
disconnecting, and the springs of the bed for the lawn chair; and for Pam a voice made by a computer,
which could say "A signature, please?", "are you busy?", "may I come in?", a "thank you" once you have signed,
"tut, tut", taps of the pen, and her voice instead of the pen. The drawers are of desks, as no filing cabinet turned up.

### The background

Chosen from a page of candidates to listen to, on 2026-12-31. Music and birds were not chosen
at first, and then were missed.

| Where you are | What you hear |
| --- | --- |
| Any room, a workspace, the lift | A slow piano: chords that take a minute, and a melody of 41 seconds. They only meet again after eleven minutes |
| The server room | Many small fans and the air conditioning, all the time. Two loops of 23 and 17 seconds |
| On the porch | Leaves, sparrows, and now and then a meadow lark |
| On [the roof](#the-roof) | The same by day. At night only the leaves |
| Asleep | Nothing. The piano fades as you fall asleep, and comes back as you sit up |
| Shutting down or logging out | It fades as you jump, with the last light, or once the last app has closed |
| At another window of the desktop around this one | Nothing, until you are back |
| Anywhere, with [the ear buds](#the-ear-buds) in | Nothing |

- **It is quiet:** the piano is about 12 dB below a footstep.
- **The birds give nothing away.** They are the same whatever your apps do, and however many
  there are. At most a passer-by learns that you have your ear buds in.
- While there is nothing to hear the computer's sound can rest, as it did before.

Not chosen: birds or room tone indoors; a recording of Satie, larger than all of this
together; one loop of a minute, which you would soon know by heart; rain, a stream or a fire,
as there is none to see; and playing on while you work elsewhere, which keeps the sound card
awake.

## Not decided

- What a session of its own still needs: a way to find a
  window in another room, and to go to a directory by name.
- Whether hidden files and directories appear. For now they do not, as with
  `ls`.
