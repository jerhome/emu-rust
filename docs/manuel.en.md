# emu-rust manual

emu-rust is a retro game player. It organizes your games into a library, downloads what is free and launches each game
with the right "core" (the program that imitates the console). This manual describes everyday use.

<!-- section: getting-started -->
## 1. Getting started

<!-- section: launch -->
### Launch the application

Open emu-rust: the library appears. At first, it is empty.

<!-- section: rom-folder -->
### The ROM folder

1. Copy your games into the `roms/` folder, one subfolder per system (for example `roms/snes/`).
2. You can also add another folder: **Settings > Games**, section **ROM folders**, then **Add**.
3. Click **Scan**. The games appear.

<!-- section: organize-roms -->
### Organize ROMs

If your games are all mixed together in `roms/`, emu-rust can organize them for you, one subfolder per system.

- **Settings > Games**: **Create the system folders** creates the empty subfolders (nothing is moved);
  **Organize ROMs…** analyzes the `roms/` folder of emu-rust (not the folders you added).
- **Preview**: nothing has been moved yet. The games that are sure are checked; the suggestions are not, and their
  reason is shown. Uncheck what you want to keep in place, then click **Organize**. The files are moved, never renamed,
  overwritten or deleted; favorites, saves, history and covers follow the games.
- **`.7z` archives**: they are moved as they are, like `.zip` files, without being decompressed. An encrypted or
  unreadable archive stays in place ("unknown system").
- **CD in a `.zip` or a `.7z`**: it is organized like the other games. It is "sure" when its first track is recognized
  by the identification database (DAT) and no other file contradicts it, or when the exact name of the archive and one
  of its tracks point to the same game. If only the exact name is recognized, it is "suggested, unchecked". Otherwise,
  you choose ("several systems possible").
- **Mega Drive `.bin` cartridge in a `.7z`** (the Mega Drive is the Genesis in North America), missing from the
  identification database: "several systems possible", you choose. The same one in a `.zip` is "sure", because
  organizing can read its header there.
- **Choice of system**: when an extension is used by several systems (`.bin`, `.iso`…), choose the system on the line of
  the game, or for the whole extension at once. **Other system…** corrects a game that was recognized wrongly. A BIOS
  found in `roms/` is reported: use **Import this BIOS…** rather than organizing.
- **Undo**: **Undo the last reorganization…** puts the games back in their original place, after confirmation. An undo
  is never stopped halfway.
- **Recovery**: if the computer shuts down while organizing, emu-rust finishes the job at the next start, thanks to the
  organizing journal (`rangement/` folder of the data). Problems are written to the **Log**.
- **Advice**: make a copy of your `roms/` folder before organizing for the first time, and close any other emu-rust
  window. Organizing is refused during a scan, a download or a game, or while a game is being extracted from its
  archive.

<!-- section: cores -->
### Cores

Each system needs a core. Open the **Cores** screen: it offers to install the recommended cores. If a core is missing
when you launch a game, the application offers to install it.

The **Cores** screen has three tabs: **Cores** (shown the first time you open it), **Core for each system** and
**BIOS**. The buttons at the top of the screen stay the same in all three.

A tab can carry a signal, the ⚠ symbol followed by a number:

- **BIOS ⚠ 2**: two required BIOS files are missing for installed cores. An optional file does not count. The top of
  the tab lists each missing file, the cores that require it and an **Import…** button;
- **Core for each system** with a ⚠: a core better suited to this computer is recommended.

The **Core for each system** tab lists all the systems; those with only one core show it without a choice. The
**BIOS** tab also lets you install the free BIOS files and the free SoundFont.

In the **Cores** tab:

- the search field finds a core by its name **or by the system** it runs (type "3DO" or "PlayStation");
- under an installed core, **Can be improved by an original file** lists the optional files (for example `gba_bios.bin`,
  or the MT-32 ROMs for PC DOS): missing, present and verified, unexpected hash, or impossible to verify; the **Import**
  button puts yours in place;
- **PlayStation BIOS**: an imported BIOS is recognized by its checksum, with its region. If the cores look for it under
  another name (for example `scph5501.bin` for a US SCPH-7001 BIOS), the import makes a copy under that name and the
  screen says so ("copy of SCPH-7001"). A BIOS from another region is reported.

<!-- section: custom-systems -->
### Custom systems

Libretro offers cores for many machines that emu-rust has not tested. You can add them yourself; nothing is guaranteed
for them.

- **Add**: on the **Cores** screen, after **Check for updates**, click **Add a custom system…**. The list shows the
  emulators that are not experimental (**Show all** adds the game engines and the experimental cores) and can be
  filtered by machine. Grayed-out cores say why: hardware rendering (planned for 11.0), CD formats not supported.
  A machine that emu-rust already supports is offered nowhere: not in the list, not in the sheet, not by the search. CD
  machines are described in "CD machines", arcade games in "Arcade".
- **Pre-tested**: in the list and on the sheet, some machines carry **Manually pre-tested** (green: a person has
  played on it) or **Automatically pre-tested** (yellow: tests without a player ran at least one game or disk). It
  does not mean that everything works. The list also offers the BBC Micro, the Commodore 128 and the Macintosh.
- **The sheet** of a core lists its machines (one checkbox each), its license, the system files it announces (never
  downloaded: **Import a BIOS…** puts yours in place) and its warnings (experimental, no save states). If emu-rust has
  not examined a core, it first asks for your acceptance, only once per core: it may contain original system files whose
  status has not been checked. Personal use only.
- **Next**, emu-rust installs the core, reads its settings in a separate process (a core that crashes does not take the
  application down with it), creates the `roms/<identifier>/` folder, scans and tells you where to put your games.
- **First launch of each game**: an "Untested custom system" warning; **Test, then launch** runs a test of a few seconds
  in a separate process. A cartridge is tested on a copy: a game that is made of several files, is in an archive or is
  larger than 256 MiB is not tested, and only the warning appears, at each launch. A CD is tested too (see "CD
  machines"), and so is an arcade game (see "Arcade"). **Works for me**
  removes the warning and the test for this system and this core (not the acceptance of the core). Computers are
  described in "Added computers": their test follows other rules. A game engine is not tested.
- **Settings > Custom systems**: name, extensions, cores (the order matters), ScreenScraper and IGDB numbers,
  **Stop warning about these system files**, **Recalculate from the core** (reads the extensions of the core again),
  **Find the identification database** (three requests at most, only one for a CD machine, by the libretro name of the
  machine; without a libretro name, no database or cover is searched for) and **Delete**.
- **Delete** removes the definition (never erased: `systems/.retired/` folder); the files, the saves and the
  `roms/<identifier>/` folder are not touched, and the games stay in the library, hidden. **Removed systems**:
  **Restore** brings them back; **Forget its games** removes them from the library for good (never the files). A system
  removed by a switch to an official system is listed as "replaced by…" without a **Restore** button (only undoing the
  switch brings it back), but **Forget its games** is offered there. If the identifier of the system is the one of an
  official system, the removal counts as a conflict: the games that belong only to the definition stay hidden until
  **Forget its games** or **Restore**, and **Forget its games** then forgets only those games (the ones the active
  system does not recognize): the games of the official system are never touched. **Forget its games and delete** is
  refused as long as one of these games remains in `roms/<identifier>/`: move them. An archive that cannot be read
  counts as a game.
- **Switch to an official system**: when a version of emu-rust officially supports a system that you had added, a banner
  at the bottom of the library (and a **Switch…** button in **Settings > Custom systems**) offers the switch. It is
  never automatic. The preview says what changes before anything is done. Three cases:
  **same folder** (no file moved, permanent), **another folder** (the games
  are organized into the folder of the official system; can be undone with
  **Undo the switch…** as long as you do not organize anything else) and **uncertain**
  (an official system has the same folder name: "is it the same machine?"; without a positive answer, nothing
  changes). Your keys (if those of the official system are different,
  you choose which ones to keep) and the core you were using (it stays the first choice) are carried over. The games
  that the official system does not recognize are kept, hidden, until **Forget its games**. If the window is closed or
  the power goes out along the way, the switch is finished at the next start, without a question; if it cannot be
  finished, the banner says why (for example: **Remove this system and finish the switch**).
- **Button names**: the core of a custom system sometimes announces the names of its buttons ("Fire", "Jump"); the key
  bindings screen shows them next to A, B, X, Y once the core has been tried or played once.
- **Systems with errors**: an unreadable definition is listed with the reason, and its games stay intact. Beyond 256
  definitions, the next ones are ignored: a single line says so, and the list is collapsed.
- **Limit**: a core that asks for hardware rendering is refused ("planned for 11.0"), even if it was only an option for
  that core and the game failed to load for another reason.

<!-- section: custom-cd -->
### CD machines

Among the custom systems, some machines read CDs: for example the PC Engine CD, the Amiga CD32 or the Neo Geo CD. You
add them like the others, with **Add a custom system…**. If the same core runs a machine with cartridges and another
with CDs (PC Engine and PC Engine CD), they are two systems, each with its own folder.

**FM Towns.** It is a CD machine played with the keyboard and the mouse: the mouse is captured at the first click. It
does not read floppy disks.

**Formats.** `.cue` with its tracks, `.chd`, and `.iso` if the core accepts it. The `.ccd`, `.toc`, `.nrg` and `.mds`
formats are not supported: convert the CD to `.chd`. They are reported in the skipped files.

**Where to put the CDs.** In the folder of the machine, `roms/<identifier>/`. A CD stored elsewhere is not recognized
for it. Keep the tracks next to their `.cue`: a track on its own is not a game.

**CD in a `.zip` or a `.7z`.** It is allowed, in the folder of the machine, with the rules of "CD in an archive": only
one CD per archive, 2 GiB at most, extracted into the cache. For a game on several CDs, extract them yourself: each in
its own archive, they are separate games with separate saves, and a `.m3u` playlist that lists them does not work.

**Recognition.** The identification database is searched for as soon as you add the machine. If you are offline, or if
nothing is found, start the search again in **Settings > Custom systems**. A `.cue` is recognized by the content of its
data track, then by its name. A `.chd` is recognized by its name only, and so is a `.iso` most of the time; so is a
track larger than 512 MiB. A CD that is not recognized can still be played, under its file name.

**Several discs.** A game on several CDs (names with "(Disc 1)", "(Disc 2)"…) has only one cover, and its discs share
the same saves, save states included. Depending on the core, you change discs during the game (**CDs…** menu), or you
choose the disc at launch ("Which disc to start?"). Keep all the discs together from the start: if you add the first one
after playing the second, the game starts again with a new save, and the old one stays on your drive. A few cores also
write files of their own, named after the disc that was started.

**Missing BIOS.** If emu-rust finds none of the system files the core announces, it warns you before the launch and
lists them, even those the core calls optional: "No BIOS found. Depending on the core, the game may not start or may not
run as well." Import yours from the **Cores** screen, choose **Launch anyway**, or **Don't warn again**.

**Amiga CD32 and CDTV.** The Amiga model (CD32 or CDTV) is forced at launch, even if you set another one for the whole
core, unless you made a setting for that game. Your Amiga games on floppy disks do not change. The CD32 needs its two
Kickstart files, `kick40060.CD32` and `kick40060.CD32.ext`, or the file that combines both, under the name
`kick40060.CD32`. **With only one of the two files, emu-rust does not warn you**, and the game may stay on a black
screen. The CDTV needs `kick34005.CDTV` and `kick34005.A500`. **With only the `kick34005.CDTV` file, emu-rust does not
warn you** either. The Kickstarts of other Amigas do not count for the warning.

**Test before the launch.** It reads the CD where it is, without copying it. A CD in an archive is extracted first. For
a game on several discs, only the first one, or the one you chose, is tested.

<!-- section: custom-computers -->
### Added computers

Among the custom systems, a machine can be a computer. Nothing is guaranteed for these machines.

**Add a computer.** Add the machine like the others, then check **This is a computer (keyboard, mouse, floppy disks)**.
emu-rust often checks the box itself. When it does not know, it asks "Is this a computer or a console?". There is no box
for CDs, arcade and game engines (Doom, Quake…).

You can change the box in **Settings > Custom systems**. emu-rust says what will change before saving. The cards are
grouped, or split, at the next scan. Version 8.5 can no longer read a machine checked as a computer.

**Keyboard and mouse.** Your keys go to the machine. The mouse is captured at the first click in the window, if the
machine uses it. The host key opens the menu and releases the mouse (see "The host key"). **Host key + M** captures or
releases the mouse, **Host key + K** opens the virtual keyboard, **Host key + J** switches between keyboard and
joystick.

In the menu, **Keyboard and mouse…** sets **Keyboard mode (this game)**, **Capture the mouse on click (this game)**
and **Mouse sensitivity (all games)**.

**Starting mode.** The ZX Spectrum, the Atari 800 and the X68000 start in joystick mode. The other computers start in
keyboard mode. Your choice for a game is remembered. The **Default mode** of **Settings > Computers** also comes
before the setting of the machine. Without a game, the machine always starts in keyboard mode. On the ZX Spectrum, the
controller acts as a "Cursor" joystick: choose that joystick in the game.

**Virtual keyboard.** The ZX Spectrum, the Atari 800, the Thomson, the Apple II, the X68000 and the Macintosh each
have their own. The VIC-20 and the Commodore 128 show the one of the Commodore 64. The other machines show a PC
keyboard.

**Special keys.** The keys your keyboard does not have are here. The keyboard page of the help lists them too, under
**Special keys of the added computers**.

| Machine | Key of the machine = your key |
|---|---|
| ZX Spectrum | Caps Shift = Left Shift, Symbol Shift = Left Ctrl |
| Atari 800 | Option = F2, Select = F3, Start = F4, Reset = F5, Help = F6, Break = Pause, Atari = key below Esc, Clear = Home, Insert = Ins |
| Thomson | STOP = Tab, CNT = Left Ctrl, RAZ = Alt, ACC = Backspace, INS = Ins, EFF = Del |
| Apple II | Open Apple = Alt, Closed Apple = Alt Gr, Control = Left Ctrl, Delete = Del, Reset = End |
| Sharp X68000 | OPT.1 = Alt, OPT.2 = Alt Gr, HELP = F11, BREAK = Pause, UNDO = End, ROLL UP = Page Down, ROLL DOWN = Page Up, KIGOU = Print Screen, TOUROKU = Scroll Lock |
| Macintosh | ⌘ = Alt, Control = Left Ctrl |

The Commodore 128 has keys of its own (Esc, Alt, Help, numeric pad): type them on the real keyboard. On the BBC Micro,
F10 is the f0 key.

**Model settings.** In **Core options**, the choice of the model comes first, for the ZX Spectrum, the Atari 800, the
Thomson, the Apple II and the PC-88. It can be set for one game or for all. Your setting always comes before the one
of emu-rust. Examples: Star Raiders (Atari 800) needs `400/800 (OS B)`, L'Aigle d'or (Thomson) needs `TO7/70`. In
L'Aigle d'or, hold the key down for a moment.

**Starting and tapes.** The game starts by itself when the core allows it. On the ZX Spectrum, tapes load by
themselves, at high speed. On the Thomson, if a tape does not start, press Start on the controller; it loads at normal
speed. For an MO5 cassette, first choose the MO5 model in **Core options**. On the Atari 800, without your
`ATARIXL.ROM`, a tape only starts if you set "SIO Acceleration" to `disabled` in **Core options**; it then loads at
the real speed.

**Saving on Thomson and Apple II.** Write protection is removed on the working copy only. You have nothing to set.

**Starting without a game.** The **Computers** menu of the library also offers the ZX Spectrum, the Atari 800, the
Thomson, the Apple II, the VIC-20, the Commodore 128, the BBC Micro and the PC-88. A machine is only there if you
added it and its core is installed.

**System files.** Some machines need them, and you provide them yourself. The sheet of the core names them.

- CD-i: the `cdimono1.zip` BIOS, in `system/same_cdi/bios/`. The game does not start by itself: choose "PLAY CD-I"
  with the controller.
- MSX and MSX2: blueMSX needs its `Machines` folder, fMSX its ROM files, in the `system` folder.
- PC-88: ROM files in `system/quasi88/`. Without them, the screen stays almost empty.
- FM Towns: the FM Towns system files.
- PC-98: none. Japanese characters need a font file in `system/np2kai/`.
- ZX Spectrum, Atari 800, Thomson, Apple II, VIC-20, Commodore 128 and BBC Micro: none to provide.

**Where what the game writes goes.** Your file is never modified. At launch, emu-rust makes a working copy of it, in the
saves folder. The game writes to this copy. You find it again the next time you play. Each core has its own copy: what
is written with one does not exist with another.

**What about a machine that is not a computer?** The game also plays on a copy. If it wrote nothing there, the copy is
removed when you quit and takes no space. Otherwise it is kept and used again. CDs, arcade games and game engines are
read where they are. Before the first launch, emu-rust warns you: "This game engine reads your files directly and could
change them." **Works for me** removes this warning.

**Free space.** Before copying, emu-rust checks the free space. If there is not enough, it says so and writes nothing.
For a copy larger than about 16 MB, it wants to keep about 200 MB more free. The first copy of a large hard disk may
freeze the window for a moment.

**Several floppy disks.** Games named "(Disk 1)", "(Disk 2)"… in the folder of the machine have only one card. A `.m3u`
file and an archive with several disk images work too. Depending on the core, you change disks during the game
(**Disks…** menu, or host key + **D**), or you choose one at launch ("Which disk to start?"). A game has 32 disks at
most.

**Test before the launch.** All the disks are copied into a test folder. Neither your file nor your working copy is
touched. Above 64 MB, the game is not tested.

**Reset.** To start again from your file: menu (**Esc**), **Reset disks…** (directly, or in the **Floppy disks**
screen). The game restarts. On a machine that is not a computer, the entry is called
**Start over from the original file…**. It only appears if a copy already existed at launch.

**Delete the working copy.** With the game closed, open its **Info** window. There is one button
**Delete the … working copy (size)…** for each core that has a copy.

In both cases, emu-rust asks for confirmation. What the game wrote is lost. Your original file is not touched, and the
other saves of the game are kept. For a computer, the save states made with this copy no longer load. If your original
file cannot be found, nothing is deleted.

On a network share that does not support file locks, **Delete the … working copy** is refused: emu-rust cannot check
that the game is closed. **Reset disks…** is still possible during the game.

If the copy holds a disk put back in the list with **Put back in the list** and whose original is not known, emu-rust
asks for one more confirmation before deleting it, during the game as well as in the **Info** window.

**Known limits.**

- The CDs of an added computer are not supported. The FM Towns is a CD machine (see "CD machines").
- MSX and MSX2: the controller is not guaranteed, the keyboard takes its place. Without the original system files,
  only cartridges may work.
- Thomson: the virtual keyboard is the one of the TO models. With an MO5 or MO6, some keys are wrong.
- Apple II: with Prince of Persia, the screen and the Space and Enter keys work, but we did not manage to move the
  character.
- PC-88: the starting setting suits the ROM files of the first model. With newer ones, change the model for the games
  that need it.
- BBC Micro: no save states.
- BBC Micro and Commodore 128: covers may be missing.
- FM Towns: CD games only, no floppy disks.
- No machine, official or added, accepts `.cmd`, `.vfl`, `.yaml` and `.rvvm` files, started alone or named in a list.
  These are text files that name other disks: the core would open them where they are and could change your originals.
  Start the image, or a `.m3u` list of images.
- The images copied from one game cannot exceed 2 GiB in total (512 MiB per image in an archive).
- An added cartridge larger than 2 GiB is refused.
- In an archive with no floppy or hard disk image, only the first game is used.
- An archive with a hard disk and floppy disks is taken for a game on several floppy disks.
- A cartridge core that looks for a file next to the game no longer finds it.
- A CD, an arcade game or a game engine is read where it is: a core that writes into it would change it.
- A game engine whose core has no info file is not recognized as such.

<!-- section: custom-x68000 -->
### Sharp X68000

**System files.** You need two, provided by you: `keropi/iplrom.dat` and `keropi/cgrom.dat`, in the `system` folder.
**Import a BIOS…** puts them in place. Without them, the game is not launched, because the core would crash. The
message names the missing files.

**Floppy disks.** The first two disks of a game are already in the two drives. The **Disks…** menu changes the one in
the second drive. To change the one in the first drive, first set the core option **Swap Disks on Drive** to `FDD0`.
If a game has more than ten disks, the core sees only the first ten.

**Hard disk.** An `.hdf` image is copied like floppy disks: the game writes to the copy. It has not been tried yet.

**Keyboard and controller.** The game starts in joystick mode. The virtual keyboard is that of the X68000. Only the
F12 key is not sent to the core. The L2 and R2 buttons of the controller do nothing by default and can be set in
**Core options**. The internal menu and keyboard of the core are not offered.

**Settings.** The processor speed, the memory and the drive changed by the menu come first in **Core options**.

There is no start without a game.

<!-- section: custom-macintosh -->
### Macintosh

**Add.** The core is Mini vMac, the machine **Apple - Macintosh**.

**The ROM.** You need your `MacII.ROM` file (**Import a BIOS…**). Without it, emu-rust warns you before the launch,
with **Launch anyway**; the screen then stays black.

**Disks.** Choose the image, or a list (`.m3u`), before you start the game. For a game on several disks or a list,
emu-rust asks which disk to start and gives only that one to the core. It cannot be changed during the game: the menu
of the core loads nothing. A program that asks for a second disk along the way therefore cannot go on.

**Your files.** Your image is never modified: the Mac writes to the working copy, and the core can only read and write
there. There is no test before the launch: emu-rust says "the test could not be prepared". There are no save states:
save in the game.

**Mouse and keyboard.** Your mouse moves the pointer, after a click in the window. The game starts in keyboard mode,
with a Macintosh virtual keyboard. ⌘ is on the Alt key. This core has no Option key. F10, Select and L are not sent:
they would cut the mouse or open the menu and the keyboard of the core.

**Limits.** SimCity 1.5 crashes (it needs a coprocessor). There is no start without a game.

<!-- section: custom-transfer -->
### Export and import a machine

In **Settings > Custom systems**, you can move a machine you added from one computer to another.

- **Export…**, next to a machine, writes a `<identifier>.emu-rust.toml` file into the folder you choose. It contains the
  definition of the machine, the keys (keyboard and controller) and the options of its cores. It contains no game, core
  or BIOS, no setting made for a single game and no controller you set up. An option that holds a folder of your
  computer is left out, and the screen says so; still, read the file again before you give it to someone.
- The file of an added computer cannot be read by version 8.5: it says the file comes from a newer version.
  **Replace** takes the "computer" box of the file.
- **Import…**, at the top of the tab, reads such a file. Nothing is written before you have answered the questions
  below.
- If the machine already exists: **Replace** or **Cancel**. Games and saves are not touched: the machine
  keeps its extensions and its cores, first, and those of the file are added. Replacing a cartridge machine with a CD
  machine, or the other way around, is refused.
- If you have set its keys or the options of one of its cores differently: **Keep mine** or
  **Use those of the file**. The options of a core also apply to the other machines that use it.
- If no core of the machine is installed: **Install and import**, **Import without installing** or **Cancel**, with a
  new acceptance of the "unverified content" if emu-rust has not examined that core. For a machine you replace, only
  the cores it already had count: with another core, its games start without their saves until the old one is installed
  again. **Install and import** is not offered if none of them exists for your system.
- A damaged file, or one with an unknown value, is rejected as a whole. It is also rejected if emu-rust supports the
  machine, or if it duplicates another machine you added.

<!-- section: arcade -->
### Arcade

Arcade games have their own custom system, **Arcade**, with a single folder.

**Add the machine.** On the **Cores** screen, **Add a custom system…**, choose **FinalBurn Neo** or **MAME 2003-Plus**,
check **Arcade**, then **Add**. The other core is added the same way: it joins the same machine. These are the only two
cores whose games emu-rust knows. As soon as the machine is added, it downloads their two arcade lists (about 34 MB),
even with a single core. Offline, try again later with **Update the lists**, in the sheet of the machine
(**Settings > Custom systems**). Other arcade cores can be added: their files are not checked.

**Where to put the games.** In `roms/arcade/`. Keep the archives as they are: neither decompressed nor renamed. If a
game needs a BIOS (for example `neogeo.zip` for the Neo Geo) or the files of a parent game (the reference version of a
game yours is a variant of), put their archives next to it, in the same folder. Subfolders are allowed, to keep two
versions of the same file: each one holds its own BIOS files and parent games. The application never downloads these
files.

**The lists.** Each core has its own: for each archive name, the title of the game and the expected files. It gives the
title shown. A game missing from the lists keeps its file name and may still start. BIOS files have no card. The cover is
searched for like for the other games (to be turned on); failing that, the title screen.

**The marks.** During the scan, emu-rust compares the archive with the list of the core that will play the game, and
marks the card:

| Mark | What it means |
|---|---|
| **missing BIOS** | The BIOS of the game is not found, or it is incomplete for this core |
| **missing parent game** | The archive of the parent game is missing |
| **other version** | Files are missing, or differ from the ones this core expects |
| **not supported** | The game needs a hard disk image (CHD) |
| **wrong file name** | The file name is not in lower case, and this core will not find it: rename it yourself |

Without a mark, either everything is there, or emu-rust does not know. The **Info** window says whether the game is
missing from the list or its files could not be checked; for a core without a list, it says nothing about the files.
When you launch a marked game, "This game may not start" names what is missing, with **Launch anyway** or **Cancel**. An
"other version" mark can be one too many with FinalBurn Neo: the game may work anyway.

**Choosing the core.** emu-rust takes by itself the one that finds every file of the game. If both do, it takes the
installed one, then your preferred core for this machine, else FinalBurn Neo. It may offer to install the other core or
to add it to the machine. To choose yourself: **Launch with…**, by right-clicking the card, with the `C` key, or in the
**Info** window (with a controller: Triangle, then **Launch with…**). Check **Remember for this game** before clicking a
core to keep that choice; **Automatic choice** forgets it. Each core has its own saves: those made with one are not used
by the other.

**Launch.** The core reads the archive where it is, without extraction or copy, the test before the first launch
included. A `.7z` suits FinalBurn Neo, not MAME 2003-Plus ("This core cannot read .7z files. Make a .zip with the same
name instead.").

**Coin, start, free play.** **Select** inserts a coin, **Start** starts the game: by default Right Shift and Enter on
the keyboard; Share and Options on the DualShock 4. The key bindings screen shows yours. With FinalBurn Neo, free play
is turned on by itself when emu-rust knows this setting of the game; your setting in **Core options** still comes first.
With MAME 2003-Plus, insert a coin, or set free play in its own menu.

**Separate sounds.** A few games read sounds from a second archive, which you provide. The **Info** window says whether
they are there. **Add the sounds…** copies your file, without changing it, to where the core reads it. It must have the
expected name, be a readable `.zip` and be 256 MiB at most. Without them, the game still starts.

**Organizing.** **Organize ROMs…** offers to move to `roms/arcade/` the archives whose name and content match a list,
BIOS files and parent games included, without ever renaming them or overwriting a file. **Limit**: a game already
stored in the folder of another machine is not offered; move it yourself.

**Vertical screen.** Arcade games with a vertical screen are shown upright, with black bars on the sides. There is no
mode for a rotated monitor.

Games that need a light gun, a trackball, a spinner or a steering wheel start, with no guarantee of being playable.

<!-- section: downloads -->
### What the application downloads, and what you provide

The application downloads only:

- the **cores** (from the official libretro site);
- the **free BIOS files** (for example EmuTOS for the Atari ST);
- the **identification databases** (libretro-database DATs): when you update or search for them, and automatically when
  you add a CD machine;
- the **arcade lists** (libretro-database): when you add the **Arcade** machine or one of its cores, then with the
  update of the databases;
- the **covers** and the information about the games (if you turn them on);
- the free SoundFont for PC DOS, **only if you ask for it**.

It **never** downloads a commercial game or BIOS. The games and the original BIOS files (PlayStation, Mega CD, known as
Sega CD in North America, Amiga Kickstart, 3DO...) are up to you: get them yourself. The application recognizes a file
by its checksum and puts it in the right place with the **Import** button.

<!-- section: library -->
## 2. The library

- **Top bar**: the search, the **All games**, **Favorites** and **Recent** views, the sort order (by title or
  **Sort: recent**), **Scan**, **ROM folder**, the **Computers** menu, **Cores**, **Help**, **Settings** and **Quit**.
- **Computers menu**: it starts a machine without a game (Atari ST desktop, Amiga Workbench / AROS, Amstrad CPC or
  Commodore 64 BASIC). It then lists the machines you added that start without a game (see "Added
  computers"). Up and Down arrows to choose, Enter to start, Esc to close.
- **Scan**: the **Scan** button goes through your folders. You can also scan each time the application opens
  (**Settings > Games**). Games are recognized by their content, not only by their name.
- **Covers**: they are turned off at first. Turn them on in **Settings > Covers**. To try again for the ones
  that are missing: **Search again for missing covers**.
- **Search**: type `/` (or Ctrl+F), then the name of the game.
- **Favorites**: select a game and press `F` (or click the star). The **Favorites** view groups them together. The
  **Recent** view keeps the last games launched.
- **Skipped files**: after a scan, **Show skipped files** gives the reason for each file that the scan could not read or
  in which it did not recognize any game. The **Log** lists them all.
- **Games on several floppy disks**: a game on several floppy disks (`.m3u` file) appears only once. Floppy disks
  numbered by their last digit (`MANIACD0.D64`, `MANIACD1.D64`) are also grouped together. You change disks during the
  game (see below).
- **Right-click on a cover**: a single menu, **Info** (`I` key), for an arcade game **Launch with…** (`C` key),
  **Reset cover** (`R` key) and, for a Mega CD game,
  **This game is a 32X CD** or **This is not a 32X CD** (`X` key).
- **Navigation**: arrow keys to choose, Enter to play, Esc to clear the search. To reach the top bar: Tab, or the Up
  arrow from the first row of games. In the bar, Left and Right go from one button to the next and Down goes back to
  the same game. From the last row, Down goes to the **Collapse** or **Expand** button of the pane, and Up goes back.

<!-- section: bottom-pane -->
### The bottom pane

The area at the bottom of the library shows the actions that are waiting, what is in progress, notes on the selected
game and the key help. You can shrink it to one line with the **Collapse** button, the `V` key or the Square button
of the controller, and open it again with **Expand**. It is expanded on first launch, then your choice is kept.

Collapsed, the pane shows what is in progress (database update, scan, covers) and, if needed, a signal:

| Signal | What is waiting |
|---|---|
| ⚠ Error | An error to read |
| ⚠ Missing BIOS | A required file is missing for the selected game |
| ⚠ Switch waiting | A switch to an official system is to be done or finished |
| ⚠ Skipped files | The scan could not read some files |
| ⚠ Controller not recognized | A connected controller needs to be set up |

If there are several, the most urgent one is shown, followed by "+1", "+2"… Click the signal to expand the pane. It
never expands by itself.

<!-- section: game-info -->
### Information about a game

Select a game, then press `I` or the Triangle button of the controller, or right-click it and choose **Info**.
Without a Triangle button, use the **Info** button at the top of the expanded pane.

The window gives the title, the system, the core used (and whether it is not installed), how the game was recognized,
its region, the **32X CD** mark if any, and its files. The paths start from the ROM folder; for a file stored
elsewhere, only its name is shown.

- **Copy** copies the text of the window.
- **Open the folder** opens the folder of the game (no such button under Docker).
- For an arcade game, the window adds the file check and the buttons **Launch with…** and, if the game has separate
  sounds, **Add the sounds…** (see "Arcade").
- **Close**, Esc or the Circle button of the controller goes back to the library, on the same game.

<!-- section: archived-cd -->
### CD in an archive

A Mega CD, PlayStation or 3DO CD, or a CD of a CD machine you added, can stay in its `.zip` or `.7z`. The archive
contains **a single CD**: a `.cue` file and its tracks, or a single `.iso`, `.chd` or, for the PlayStation only, `.pbp`
file. On first launch, emu-rust asks to
**extract** it into its cache and shows the space needed; this can take a long time. After that, the CD is reused
without a question. Your archive is never modified. The saves and the states bear the name of the archive.

- **Where to put the archive**: in `roms/megacd/`, `roms/psx/` or `roms/3do/`. Anywhere else, a CD missing from the
  identification database stays in the unclassified files. For a machine you added, the archive must be in its folder
  `roms/<identifier>/`.
- **Changing discs**: it is not possible during the game. For a game on several CDs, extract them, or convert each one
  to `.chd`.
- **Space**: 2 GiB at most per CD, for the archive as well as for the extracted content. A CD larger than the cache is
  refused: increase the cache (see "Extraction cache"). **Settings > Storage**, **Delete extracted CDs** frees the
  space, after confirmation; they will be extracted again when needed, and your saves are kept.
- **On the command line** (`--core` and `--rom`), the CD is extracted without a question: the space needed, then the
  progress, are displayed. Ctrl+C stops the extraction.

<!-- section: 7z-archives -->
### `.7z` archives

A game can stay in its `.7z` archive, as in a `.zip`: cartridges, floppy disks, DOS games and custom systems. Your
archive is never modified. For CDs, see "CD in an archive". Arcade games are never taken out of their archive (see
"Arcade").

- **Launch**: when emu-rust has to take the game out of the archive, a "Preparing the game…" window shows the progress.
  **Cancel** (or Esc) stops everything. A cartridge is taken out at each launch, into a temporary folder.
- **Floppy disks**: as with a `.zip`, what the game writes to them is kept. Your archive itself does not change.
- **DOS games**: if the core does not read `.7z` files, emu-rust converts the archive on first launch, then reuses that
  copy. Your progress is stored separately.
- **Unprotected copy** (rare): if emu-rust cannot protect the working copy, it asks **Play anyway** or **Cancel**. With
  **Play anyway**, what the game writes to its floppy disks is lost when you quit, and there are no save states during
  the game: none can be saved or loaded. Floppy disks already saved are kept, but this game does not use them.
- **Same game as a `.zip`, then as a `.7z`**: these are two different files. With the same core, the `.7z` launched
  after the `.zip` stores its saves under "Game (2)" and starts from scratch. Those of the `.zip` stay intact.

Limits:

- An encrypted archive (with a password) is refused.
- The zstd, lz4 and brotli compressions, offered by some programs, are not read. Create the archive again with the usual
  7-Zip compression (LZMA2).
- `.rar` files and archives in several parts (`.7z.001`, `.7z.002`…) are not read. An archive inside another archive is
  not opened.
- Also refused: a `.7z` file larger than 1 GiB (2 GiB for a CD), an archive with more than 4,096 files, a file list that
  takes more than 10 seconds to read, and an archive that needs more than 256 MiB of memory.
- A converted DOS game takes up the space of the decompressed game.
- If a DOS core does not read `.7z` files, it does not accept any in an `.m3u`, or added from the **Disks** menu.
- **Going back to version 8.0**: do not go back to it with the same library. Its scan does not see `.7z` files and
  removes their games from the list (favorites, history and covers lost). The saves and the per-game settings stay on
  the disk.

<!-- section: sega-cd-32x -->
### Sega CD 32X games

A few Mega CD games also need the 32X (for example the 32X version of Night Trap). They run only with the **picodrive**
core: the application never launches them with genesis_plus_gx, and offers to install picodrive if it is missing. Such a
game has the **32X** badge. It is recognized by its disc or by its name ("(Sega CD 32X)", "(Mega CD 32X)", "(CD 32X)"…).
Otherwise, mark it yourself: right-click it and choose **This game is a 32X CD**, or select it and press the `X` key.
The mark is kept in `config.toml` (`[library] cd32x`); the saves made with the other core are not carried over. The same
key removes the mark.

<!-- section: original-files -->
### Original files of the selected game

When the core that will launch the selected game requires a file that you must provide (BIOS, Kickstart, MT-32 ROM…), or
works better with it, a banner appears in the pane at the bottom of the library (pane collapsed: the
**⚠ Missing BIOS** signal if a required file is missing). For each file, it says whether it is **missing**,
present with an **unexpected hash** (another version) or **not verified**, and what it brings. The **Import…** button
opens the import; an unknown file can be imported anyway, as "not verified".

<!-- section: footer-log -->
### Footer and log

At the bottom of each screen (library, Settings, Cores, Help, setup wizard, and the in-game menu): the version of
emu-rust, then the **Log** button. The button shows the number of unread errors and warnings. The **Log** lists the
technical messages of the application and the cores, with a filter (**Errors**, **Warnings**, **All**), **Copy the log**
and **Open the log folder**. PgUp / PgDn scroll, Esc goes back to the previous screen. The log is also written to
`logs/emu-rust.log` (in the data folder); the file of the previous session is kept as `emu-rust.log.1`.

<!-- section: in-game -->
## 3. In game

<!-- section: menu -->
### The menu

Press **Esc**: the menu opens and the game pauses. There you can resume the game, save, load, change disks, set up the
controller or quit.

At the bottom of the menu, **Recent messages** repeats the messages shown during the game (with the time); **Copy**
copies them all. The **Log** button in the footer opens the log without leaving the game; Esc goes back to the menu.

<!-- section: host-key -->
### The host key ("computer" systems)

On computers (Atari ST, Amiga, PC DOS, Amstrad CPC, Commodore 64 and the computers you added), the keyboard belongs to
the game. A shortcut therefore uses a separate key, the **host key**: **Right Ctrl** by default.

- Host key alone: opens the menu.
- Host key + a letter: a shortcut (see the table in section 4).

If your keyboard has no Right Ctrl, another key can be chosen in the configuration. On a Mac, the right ⌘ key is
possible.

<!-- section: saves -->
### Saves

There are two kinds of saves.

- **Save state**: a complete snapshot of the game at a given moment. There are several slots. **F2** saves, **F4**
  loads, **F6** / **F7** change the slot. Caution: for games on floppy disks, the state does not contain the floppy
  disks.
- **State picture**: the menu shows a small picture of the game, taken when the state was saved, for the chosen slot,
  and in the question "Load this state?". States made before version 8.6.1 load as before, with "no picture"
  next to the date. A state saved right after a load or a reset, before the game has resumed, has no picture either.
  "Unreadable" means that the file in that slot cannot be read.
- **Replacing a state**: "Save state", in the menu, asks before replacing a state and shows its picture. The suggested
  answer is **No**. **F2** and the controller shortcut replace it at once, without asking.
- **State refused (Amiga, Atari ST, Commodore 64 and DOS floppy disks)**: a state remembers the working copy it was made
  with. It is refused after **Reset disks…**, after the saves folder has been moved, or if that folder is opened through
  another path (a link, for example).
  The same applies to the computers you added.
- **State from before version 8.1 (Amiga, Atari ST)**: emu-rust asks for confirmation before loading it, because the
  game could write to other floppy disks, even those of another game. The suggested answer is **No**.
- **In-game save**: the one made by the game itself (cartridge with a battery, memory card, save file). It is made
  through the menus of the game and is kept automatically.

<!-- section: change-disk -->
### Change floppy disks

For a game on several floppy disks: **Disks** menu, or host key + **D** (next disk). Your original games are never
modified: the game writes to a working copy.

<!-- section: keyboard -->
## 4. Keyboard

Default shortcuts in game (without the host key):

| Key | Action |
|---|---|
| Esc | Menu |
| P | Pause |
| F5 | Reset the game |
| F2 / F4 | Save / load the state |
| F6 / F7 | Previous / next slot |
| Space (held) | Fast-forward |
| F11 | Full screen |
| F3 | Show the statistics |

On a laptop where the F keys need the Fn key, use **Ctrl + letter**: S saves, L loads, `,` and `.` change the slot, R
resets, F full screen, I statistics.

On computers, with the host key held:

| Host key + | Action |
|---|---|
| S / L | Save / load the state |
| `,` / `.` | Previous / next slot |
| R | Reset |
| P | Pause |
| Space (held) | Fast-forward |
| F / I | Full screen / statistics |
| K | On-screen virtual keyboard |
| M | Capture or release the mouse |
| J | Switch between keyboard and joystick |
| D | Next disk |

The mouse is captured at the first click in the window; the host key releases it.

For consoles, the keyboard imitates the controller. By default: arrow keys (or WASD) for the D-pad, Enter for Start,
Right Shift for Select. To change the keys, open the menu, then the key bindings.

Outside a game:

| Key | Action |
|---|---|
| Ctrl + Tab | Next tab (Settings, Cores) |
| Ctrl + Shift + Tab | Previous tab (Settings, Cores) |
| I | Information about the selected game (library) |
| C | Launch with…, for an arcade game (library) |
| V | Collapse or expand the pane (library) |

These keys do nothing while you are typing or when a window or a menu is open. You can also reach the tabs with Tab,
then move from one to another with the Left and Right arrows; Down enters the tab.

<!-- section: controllers -->
## 5. Controllers

Outside a game, the D-pad, Cross and Circle move, select and go back. In addition:

| Button | Action |
|---|---|
| L1 / R1 | Previous / next tab (Settings, Cores) |
| Triangle | Information about the selected game (library) |
| Square | Collapse or expand the pane (library) |

Without these buttons, the D-pad reaches the tabs, the pane and its "Info" button. In a game, menu included, none
of this applies.

<!-- section: dualshock-4 -->
### DualShock 4 (PlayStation 4 controller)

Connect it by USB or Bluetooth, before or during use. A notification shows the player it is assigned to. The first one
connected is player 1. The keyboard can still be used at the same time.

The **PS** button (or **Share** if your system keeps PS for itself) is the shortcut button. Hold it, then:

| PS + | Action |
|---|---|
| Options | Menu |
| Share | Pause |
| R1 / L1 | Save / load the state |
| Right / Left | Next / previous slot |
| R2 (held) | Fast-forward |
| Triangle | Full screen |
| Square | Reset |
| Cross | Statistics |

A short press on PS does nothing: no menu by accident.

<!-- section: unknown-controller -->
### Controller not recognized (since version 7.2)

Cheap USB controllers (SNES style) are sometimes not recognized, or have misplaced buttons. You can teach them to the
application once; it remembers them for that model.

1. Connect the controller. If it is unknown, a notification says: "Controller not recognized".
2. Open **Settings > Controllers**. For each controller, the list says: recognized, learned or not recognized.
3. Click **Set up** (also possible for a recognized controller whose buttons are wrong).
4. Choose the shape of your controller: SNES, NES, Mega Drive 3 buttons or 6 buttons.
5. Follow the prompts, one button at a time ("Press: A"). Start with the D-pad.
   **Skip** skips a button, **Back** goes back, **Cancel** (or Esc) gives up.
   A button that is already used is refused with a message.
6. At the end, click **Save**.

The learned controller is matched by itself each time it is connected. **Forget** erases what was learned. While it is
being learned, the controller does not control the menus: use the mouse or the keyboard.

On a learned controller, **Select** is the shortcut button (like PS on the DualShock): Select + Start opens the menu,
Select + R1 saves the state, Select + L1 loads it. Pressed **alone**, Select is still sent to the game (many games need
it); during a combination, the game may see it for a fraction of a second before the second button is pressed.

<!-- section: settings -->
## 6. Settings

Open **Settings** from the library. The settings are spread over seven tabs, each scrolling on its own. The
application remembers the last tab used until it is closed.

**Games** tab:

- **ROM folders** and the scan when the application opens; **Create the system folders** and **Organize ROMs…** (see
  "Organize ROMs");
- **Identification databases** (DAT): they help recognize and name the games; update button.

**Covers** tab:

- **Covers**: turning them on, and trying again for missing covers;
- **Credentials** for the optional cover services (passwords are never displayed).

**Controllers** tab: list and setup of controllers (since 7.2).

**Computers** tab: the **Default mode** of the keyboard (automatic, keyboard or joystick) and **Automatic fast
loading**.

**Storage** tab:

- **Archives**: the size of the extraction cache (see "Extraction cache") and **Delete extracted CDs**;
- **DOS games**: **Clear DOS cache** deletes the copies of games in folders and of games taken from a `.7z`, made again
  when needed (those of a game in progress in another window are kept). Your saves are not touched.

**Custom systems** tab: edit, delete and restore the systems you added (see "Custom systems").

**Application** tab:

- **Show the terminal** (after restart): on Windows, the black window is hidden by default; check the box to see it
  (emu-rust then restarts with `emu-rust-cli.exe`, located next to it). On a Mac, the application opens again in the
  Terminal. Mostly useful for troubleshooting;
- **Langue / Language**: French or English. The interface changes right away and the choice is kept. You can also choose
  it in the setup wizard, or with the **FR / EN** button of the footer, even in game (in the menu). The **Log** is
  always in English;
- **Run the setup wizard again**.

At the top of the page, **Open the log** leads to the **Log** page (see "Footer and log").

On Windows, the command-line options (`--help`, `--install-core`…) go through `emu-rust-cli.exe`: `emu-rust.exe` has no
console.

Do not forget to click **Save** after a change: the button is visible in every tab, and changing tab loses
nothing.

<!-- section: extraction-cache -->
### Extraction cache

This is the maximum space for the copies of floppy disks (including those from a `.zip`), the DOS games taken from a
`.7z` and the extracted CDs. It is 2 GB by default (2000 MB in **Settings > Storage**), and 1 GB at minimum; the **-**
and **+** buttons change it.

Before taking a new game out of a `.7z`, emu-rust makes room if needed, by deleting the least recently used copies among
those it can make again identically: floppy disks taken from a `.7z` and never modified, converted DOS games (your DOS
progress is not touched) and extracted CDs.

The following are never deleted:

- floppy disks the game has written to, or to which you have added one from the menu;
- the copy of a floppy disk game that has a save state;
- the copy of a game in progress;
- the copies of floppy disks taken from a `.zip` and the copies made by a previous version;
- a CD whose folder you have modified by adding a file to it.

An extracted CD can be deleted even if it has a save state: it comes back to the same place. If the copies that are kept
already take up too much space, the old CDs are deleted anyway, the new one is extracted and emu-rust warns you that the
cache exceeds its limit.

The limit can therefore be exceeded: these copies count toward the space used. If deleting the rest is not enough,
nothing is deleted (except the old CDs), the game launches anyway and the **Log** advises you to increase the cache. The
only exceptions: a DOS game or a CD larger than the whole cache is refused; in that case, increase the cache.

<!-- section: troubleshooting -->
## 7. Troubleshooting

**Copy an error message.**
Error messages can be selected with the mouse, and they come with a **Copy** button. Include the text, or the whole
**Log** (**Copy the log**), when you report a problem.

**A yellow banner mentions a BIOS or an original file.**
This core works better with (or requires) a file that you must provide. Click **Import**, choose your file: it is
recognized and put in place. If the banner says that the file is optional, the game launches anyway. The application
never downloads these files.

**"Missing BIOS" at launch.**
The system requires a BIOS (for example the Mega CD). Import yours from the **Cores** screen, **BIOS** tab, then launch
the game again.

**A game does not launch: "Missing core".**
Click **Install**, or open the **Cores** screen.

**No sound.**
Check the system volume and the selected audio output. The sound is muted while paused and during fast-forward. With
noVNC (browser), there is no sound. If the problem remains, look at the **Log**.

**A `.7z` game does not appear.**
Run a scan, then **Show skipped files**: the reason is given there. See also the limits in "`.7z` archives".

**"CDs cannot be read from an archive".**
This system does not read archived CDs (see "CD in an archive"). Extract the archive, or convert the CD to `.chd`.

**A save state is refused.**
The floppy disks have been reset or the saves folder has changed since then (see "Saves"). Continue from the save made
by the game itself.

**A cover is missing.**
Turn on covers in **Settings > Covers**, then run **Search again for missing covers**. Offline, only the cache is used.

**The game is slow on a modest Mac.**

- Keep the default settings: they are light.
- For the Amiga, prefer the lighter core (puae2021) on the **Cores** screen, **Core for each system** tab.
- For the Commodore 64, keep the default core (the other one is about five times slower).
- For the PlayStation, keep the default core (fast).
- Close other applications, and avoid long fast-forwards.
- F3 shows the statistics, to see whether the picture keeps up.

**The host key does not respond (Mac).**
Some small keyboards have no Right Ctrl: choose another host key in the configuration.

**A setting is not saved.**
If the configuration file is invalid, the application says so: the settings apply to this session only. Correct or
delete `config.toml` in the data folder.
