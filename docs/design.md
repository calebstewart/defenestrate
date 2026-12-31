# Defenestrate design

Defenestrate is a toy desktop environment, not a daily driver. You walk around
a first-person 3D world where applications are literal windows on the wall. The
name is a pun on throwing things out of windows, and closing an app does that.

The choices below were made on 2026-12-30 from an interactive mock-up. How it is
built, and how far that has got, is in [architecture.md](architecture.md).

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

The lift comes with more than six subdirectories, or more than three symlinks
to directories. Only the kind that does not fit leaves the walls.

### Getting around

- Walk into a door or portal, or click it from anywhere in the room. The
  picture fades briefly between rooms.
- Going down, or through a portal, you come in at the entrance with `../`
  behind you. Going up, you come out of the door you went down by.
- The way back through a portal is not `../`, which leads to the parent of
  where you are now.
- A door you may not open, or a boarded portal, says so and stays shut.

### The lift

Chosen from a second mock-up, on 2026-12-30.

- It stands open where the first door would be, facing you as you come in. No
  doors stay beside it, which leaves room for two more windows.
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
  It opens in the floor too, because a full room has no such wall left.
- It stays open until you fire again. The other end is in the foyer, signed with
  where it leads back to.
- A window you carry comes along: fire first, then pick it up, or switch to the
  gun and back.
- A new door that needs its place closes it. At home the gun only fizzles.

Not chosen: seeing home through the portal, which means drawing a second room
every frame; and a house-shaped hole, more an icon than a portal.

### What you hold

Chosen from a sixth mock-up, on 2026-12-30.

You have three things with you from the start: the portal gun, a key and a
tablet. A window you carry is the fourth.

| In hand | Left click | Right-click or G |
| --- | --- | --- |
| Gun | Touches the room: doors, windows, the cabinet | Fires |
| Key | Locks | Locks |
| Tablet | Raises it to type | Raises it to type |
| Window | Hangs it up, or throws it out of the real window | Nothing |

- **The wheel** goes from one to the next and round again. What you hold drops
  out of view and the next comes up. Passing something never uses it.
- **Tab** makes you look down into the bag at your side, where everything lies as
  it happened to fall: differently each time, but never quite buried. Click
  something, or press its number, and you look up with it in your hands. The
  wheel and Enter work too. Tab, Esc or the release key looks up again, to
  exactly where you looked before.
- Both only work while you walk. A window you type in gets Tab and the wheel.
- With the key or the tablet out, a click never reaches the room, so doors and
  the rest lose their outline. Windows keep theirs, because E and Q still work.
  You can still walk through a door.
- **The key** leaves you two seconds to think again, like the one on the hook at
  home. That one is a spare and always hangs there.
- **A window you carry** is tucked away when you switch. E brings it back, and E
  again hangs it. You can still only carry one. Tucked away, Q does not throw it.

**The tablet** has one terminal in it, which goes where you go.

- Raised, it is as large and as sharp as a window you snapped to, but you stay
  where you stand. The release key lowers it.
- The terminal starts the first time you raise it, in the room you are in. After
  that it keeps its shell, wherever you go. What you start from it hangs on the
  wall of the room you are in by then.
- When its shell exits the screen goes dark. The next one starts where you are.
- It stays on the tablet: it cannot be hung up or thrown out. T is for terminals
  on the wall.
- Locking hides it with everything else, and gives it back as it was. Logging out
  asks it to close.

The bag has room for more: the application launcher is to go in it too.

Not chosen: a tray, or a bag with a pocket for everything, which is tidier but
less silly; a ring around the crosshair, more a game's menu than a thing in the
world; a laptop, whose keyboard would take a third of the lines; only right-click
using what you hold, unlike the key on the hook; a shell for each room; and
picking the key and the tablet up at home first.

### The home room

Your home directory is a normal room with a bedroom built onto the back, 4 m
longer than any other. The front part is unchanged, and only the two window
spots on the back wall move. The furniture stays clear of every window spot and
of your view of it. Each way out means one thing: the bed is for sleeping, the
front door logs out, the key beside it locks, and the window and the red button
shut down.

- **The bed** has its headboard against the right-hand wall and a nightstand on
  each side. Click it to lie down. Sleep and Get up hang from the ceiling, and
  the lights go down. Esc or the release key gets you up. For now sleeping only
  pretends: the lights go out and you wake up.
- **The window** stands open, with curtains, two steps up to it and a sign.
- **The red button** is in the foyer, beside the front door. **The key** hangs on
  the door's other side.
- **The dresser and the desk**, with a CRT computer and a chair, stand opposite.
  They do nothing yet.
- **The foyer** is a small hall behind the room, through a wide arch. The front
  door at its end logs you out, and `../` is on its side wall. If that is a
  lift, coming down in it brings you out here.
- With no directory named, you start just inside the front door.

### Leaving: lock or log out

Chosen from a fifth mock-up, on 2026-12-30.

Both take you out to the porch, where you see your own front door shut and a
light behind its frosted glass. **Light on means your apps are still running.**

- **The key** hangs on a hook beside the door. Click it and it locks the door
  behind you, which takes two seconds. Until then Esc or the release key takes
  you back in without a password. S does not, since a password may start with it.
  Typing ends the wait and counts. Nothing is closed.
- **The release key and L** lock from any room, whatever you are doing, at once
  and with no way back: that is for when you walk away.
- The key is blank. Each character of your password cuts a tooth. Enter puts it
  in the lock, where it turns, and the door opens. A wrong one rattles and comes
  out blank. Esc starts over.
- You come back to exactly where you were: the room, the spot, the window you
  typed in or carried, and halfway through a door if that is where you were.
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

For now the lock only pretends. Any character opens it, and the screen says so,
to keep people from typing a real password. What you type is counted, never kept.

Not chosen: signs that hang down when you click the door, which take two clicks
for either; dots on a card, which is a text box on a door; and a blurred room
behind the glass, which could show what is on your screen.

### Shutting down

Chosen from a fourth mock-up, on 2026-12-30.

- **Defenestrate yourself.** With the gun in your hands, click the home room's window and
  you climb up to it. Click again and you jump, past the floors below, towards a
  mattress on the lawn. The picture closes in a circle before you land.
- **The big red button** is the plain way, on the knob side of the front door
  like a light switch. Click to lift its cover, and again to press it. The
  lights go out in three steps, and the button glows last.
- The first click is always safe, and waits as long as you like. S, Esc or the
  release key takes you back from the window. The cover falls shut if you step
  back or look away. A double click counts as one, and walking into either does
  nothing.
- What you hold decides what the window does. A window in your hands is thrown
  out, as anywhere. One in your bag stays there while you jump. The key and the
  tablet do what they do anywhere. Other rooms' windows are shut, without steps
  or a sign, and without a window in your hands they do nothing.
- For now it only pretends. Your apps stay open, and after a moment of black you
  wake up in bed.
- Once Defenestrate runs as a session of its own, the second click asks every
  app to close before you fall or the lights go out. One that does not keeps you
  in, as with logging out. Then the picture stays black.

Not chosen: a giant plug to pull out of the wall, which promises a power cut
when this must wait for unsaved work; jumping from every room, since those are
where you throw things out; and a sign over the bed, seen only by lying down.

### The filing cabinet

Click it and the drawer slides open, about 15 folders at a time. The full name
of the folder you point at shows at the bottom of the screen. Clicking one opens
the file in its usual application and closes the drawer.

## Visual style: cozy low-poly office

Warm wood, flat-shaded shapes and daylight. It was chosen because:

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
goes to the app except the release key.

| Action | Result |
| --- | --- |
| Aim at a window | Dashed outline; keys still walk |
| Click | The camera glides square to the window (the default) |
| Shift+click | The camera stays where it is and you type from there |
| Tap Super, or Right Ctrl when nested | Releases the window; after a snap, the camera returns to where you stood |

- A solid outline marks the window that has the keyboard.
- Esc does not release, because vim and most dialogs need it.
- Nested in another desktop, that desktop may take Super first, hence Right
  Ctrl. Tapped again while walking, it gives the mouse back.
- Snapping should stop where one window pixel covers one screen pixel when the
  window fits, so text is as sharp as on a normal desktop.

### Readable text

Calculated for a view 1920 pixels wide with a horizontal field of view of about
85°, and a window 3.3 m wide showing 660 pixels across with 14 px text:

| Distance | Text height on screen |
| --- | --- |
| 9.5 m | about 8 px: recognisable, not comfortable to read |
| 5.3 m | about 14 px: same as a normal desktop |
| 4 m | about 18 px: comfortable |

Windows therefore need to hang large for typing while standing to work from
mid-room.

### Staying, carrying and closing

- A window stays in the room where it was opened. A new terminal starts in that
  room's directory.
- E picks up the window you aim at. You hold it low on the right, turned in
  towards you, and it swings with your arms as you walk. It keeps running, and
  comes with you through doors. A dashed outline shows the free spot it would go
  in, and E or a click hangs it there.
- Q throws out the window you carry or aim at. So does clicking the room's real
  window with one in your hands.
- Closing a window throws it out of the room's real window, so every room has
  one. The app gets a normal close request first, so it can ask about unsaved
  work. If it does, the window goes back on the wall with the question in front.
- A window whose app closes by itself flies out too.

### Menus and dialogs

- Menus may spill over the frame and onto the wall, but not into the floor.
- A dialog hangs just in front of its window, in a frame of its own. It takes
  the keyboard only if its window had it, and gives it back on closing. Click
  either one to switch.

## Not decided

- What Defenestrate still needs before it can run on its own: a way to open apps
  other than terminals, to find a window in another room, to go to a directory
  by name, notifications, a clock and other status, and a lock that checks
  passwords.
- Whether hidden files and directories appear. For now they do not, as with
  `ls`.
- What to show when a new window opens in a spot behind you.
