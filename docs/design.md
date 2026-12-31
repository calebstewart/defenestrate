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

- Whether hidden files and directories appear. For now they do not, as with
  `ls`.
- What to show when a new window opens in a spot behind you.
