emu-rust - frontend libretro (usage personnel)
==============================================

(English version below, after the French one.)

Aucun core, BIOS ni jeu n'est fourni. Vous fournissez le core libretro et la ROM.

0. Cores depuis l'application
-----------------------------
Sans argument, emu-rust ouvre la bibliothèque de jeux : indiquez le dossier de vos ROMs dans Réglages > Jeux, lancez
le scan, puis installez les cores depuis l'écran Cores, ou en ligne de commande :
  emu-rust --install-core recommended      (aussi : --list-cores, --update-cores)
Sous Windows, deux exécutables : emu-rust.exe (interface, sans console) et emu-rust-cli.exe (console : à utiliser pour
les commandes en ligne, p. ex. emu-rust-cli --install-core recommended, --help, --version, afin de voir leur sortie).
Les cores sont téléchargés depuis le buildbot libretro (HTTPS), vérifiés, et rangés dans le dossier de données
(cores/). Les BIOS ne sont jamais téléchargés : l'écran Cores indique ceux qui manquent. Les jaquettes sont
désactivées par défaut (activation dans Réglages > Jaquettes).
La méthode manuelle ci-dessous reste possible : --core accepte un chemin.
Archives : les cartouches, disquettes et jeux DOS se lisent aussi dans un .zip ou un .7z (sans mot de passe). Un CD
Mega CD, PlayStation ou 3DO en .zip ou .7z est extrait au premier lancement : un seul CD par archive, 2 Gio au plus.

0a. Journal et terminal (7.5)
---------------------------
Journal : bouton « Journal » (pied de page de la fenêtre) : messages et erreurs récents de l'application, copiables.
Terminal (Windows) : Réglages > Application > « Afficher le terminal (après redémarrage) » ouvre une console avec
emu-rust.exe, utile au diagnostic ; sans ce réglage emu-rust.exe n'ouvre aucune fenêtre de terminal.

0b. Atari ST (2.0)
------------------
Core : hatari (écran Cores). BIOS : EmuTOS 1.4 (GPL-2.0-or-later, libre), proposé et téléchargé automatiquement
par l'application (HTTPS, SHA-256 vérifié) sous le nom system/tos.img. Aucun TOS Atari commercial n'est téléchargé ;
un tos.img que vous avez placé vous-même n'est jamais écrasé.
Disquettes : .st .msa .stx .ipf .dim (ou en .zip / .7z), ou .m3u pour plusieurs disquettes (copies de travail :
l'original reste intact).
Touche hôte : Ctrl droit partout, macOS compris (⌘ droit réglable en repli). Seule : menu. Avec une autre touche :
  S / L = sauvegarder / charger l'état   , / . = emplacement -/+   R = reset   P = pause   F = plein écran
  I = stats   Espace (maintenu) = avance rapide   K = clavier virtuel   M = capturer / libérer la souris
  J = mode Clavier / Joystick   D = disquette suivante (menu Disquettes aussi)
Souris : capturée au premier clic dans la fenêtre ; libérée par la touche hôte (menu) ou Hôte + M.
Sous noVNC ou WSLg la capture n'est pas disponible : la souris reste libre (utiliser le clavier virtuel).

0c. Amiga (3.0)
---------------
Cores : puae (par défaut ; précis, A500 à A4000 / CD32) et puae2021 (plus léger, recommandé sur Mac Intel), écran Cores.
Disquettes : .adf .adz .dms .ipf (lecture seule) .fdi, disques durs .hdf, archives WHDLoad .lha, les mêmes en .zip ou
.7z, ou .m3u pour plusieurs disquettes (DF0, DF1, ...). Les écritures se font sur des copies de travail : l'original
reste intact. Rangez vos jeux dans
un dossier amiga/ de la bibliothèque (le dossier distingue .ipf Amiga et Atari ST). Le modèle de machine se déduit
des étiquettes du nom de fichier, p. ex. (A1200) ou (A500+), sinon A500 ; réglable par jeu.
Kickstart : jamais fourni ni téléchargé (propriété de Cloanto / Commodore). Sans Kickstart, le core utilise AROS, une
ROM libre intégrée au core (compatibilité limitée : certains jeux ne démarrent pas). Pour une meilleure compatibilité,
importez le vôtre : écran Cores ou dialogue AROS, bouton « Importer un Kickstart... » ; l'application reconnaît le fichier
par son empreinte et l'installe sous le nom attendu par le core (system/kick34005.A500, kick40068.A1200, ...). Un
fichier remplacé est conservé (suffixe .user-<date>). Voir aussi docs/bios-utilisateur.md.
Touches : Alt gauche / Alt droit = Amiga gauche / droite. Touche hôte : Ctrl droit (menu), comme pour l'Atari ST.
Mode d'entrée par défaut : Clavier (souris capturée au premier clic) ; Hôte + J bascule en joystick.
Le bouton « Dossier des ROMs » (bibliothèque) ouvre le dossier dans l'explorateur de fichiers ; sous Docker
il affiche le chemin du volume (/data/roms) et, si EMU_HOST_ROMS_DIR est défini, le dossier de l'hôte monté dessus.
Licences non embarquées dans le binaire : AROS (AROS Public License 1.1) est fourni par les cores puae et puae2021
(GPL-2.0) ; les DAT d'identification (No-Intro, TOSEC, WHDLoad) sont téléchargés à la demande depuis leurs dépôts et
gardent leur propre licence. Aucune ROM, aucun Kickstart ni Workbench n'est distribué avec emu-rust.

0d. PC-DOS (4.0)
----------------
Core : dosbox_pure (écran Cores). Jeux : un dossier par jeu, un .zip ou un .7z dans un dossier dos/ de la
bibliothèque ; les dossiers sont copiés dans le cache (cache/dosbox_pure/, supprimable : Réglages > Stockage > Vider le cache DOS),
l'original reste intact. Aucun jeu ni système DOS commercial n'est fourni ou téléchargé.
Musique MIDI (facultative) : SoundFont GeneralUser GS 2.0.3, téléchargé **seulement sur votre action** (écran Cores,
onglet BIOS) depuis https://raw.githubusercontent.com/mrbumpy409/GeneralUser-GS/684543d5e5efaef08d02be50dcda8d552478fa60/GeneralUser-GS.sf2
(HTTPS, SHA-256 vérifié), rangé dans system/GeneralUser-GS.sf2. Licence : « GeneralUser GS License v2.0 » (S. Christian
Collins ; usage libre, redistribution et modification permises ; pas une licence OSI), https://github.com/mrbumpy409/GeneralUser-GS .
Il n'est ni empaqueté ni redistribué avec emu-rust. MT-32 / CM-32L : ROM Roland commerciales, à importer vous-même.
Licences non embarquées dans le binaire : dosbox_pure (GPL-2.0) est téléchargé depuis le buildbot libretro et garde sa
licence ; le DAT d'identification DOS.dat (libretro-database, dépôt sous CC-BY-SA-4.0 ; source
https://github.com/robloach/libretro-database-dos, sans licence propre) est téléchargé à la demande et n'est pas
redistribué. Les données de THIRD-PARTY-DATA.txt (section « DOS » de System.dat : empreintes MT-32) sont inchangées.

0e. Amstrad CPC et Commodore 64 (5.0)
-------------------------------------
Cores (écran Cores, téléchargés depuis le buildbot libretro, HTTPS, vérifiés) : cap32 (Amstrad CPC / GX4000, GPL-2.0) ;
vice_x64 (C64, GPL-2.0, par défaut) et vice_x64sc (C64, plus précis mais environ 5 fois plus lent : à réserver aux démos
et jeux à effets de raster ; installable depuis l'écran Cores).
ROM système : intégrées aux cores, jamais extraites, copiées ni téléchargées par emu-rust ; aucun fichier à fournir
pour démarrer (l'écran Cores indique « intégrées au core »).
  CPC : "Amstrad has kindly given its permission for its copyrighted material to be redistributed but Amstrad retains
  its copyright." (une partie du code est (c) Locomotive Software, CP/M (c) Digital Research ; ROM fournies par cap32).
  C64 : KERNAL, BASIC, CHARGEN et DOS 1541 (c) Commodore Business Machines, fournis par le core VICE ; statut de licence
  incertain (aucune permission connue), utilisées ici pour un usage personnel.
JiffyDOS (commercial, facultatif) : jamais fourni. Si vous le possédez, importez-le (écran Cores, « Importer un
BIOS... ») : l'application le reconnaît par son empreinte et l'installe dans system/vice/.
Contenus : CPC .dsk .cdt .voc .sna .cpr .zip .7z .m3u ; C64 .d64 .d71 .d81 .g64 .nib .t64 .tap .prg .p00 .crt .zip .7z
.m3u.
Les écritures sur disquette se font sur des copies de travail (l'original reste intact). Cassettes : menu Cassette
(Lecture, Arrêt, Rembobiner) ; le chargement est accéléré automatiquement quand le core le permet.
Mode d'entrée par défaut : Joystick (CPC et C64) ; Ctrl droit + J bascule en mode Clavier. Touche hôte : Ctrl droit.
Bases d'identification (non embarquées, téléchargées à la demande depuis libretro-database et gardant leur licence) :
CPC = clean-cpc-db (MIT) puis TOSEC ; C64 = No-Intro. Aucune ROM, disquette ni cassette commerciale n'est distribuée.
Programmes de test libres (outils de développement seulement) : rpg-adventure (CPC, MIT), uberswap et Kidelyneen
(C64, licences du dépôt d'origine), Wild Snake Boa (C64, licence du dépôt d'origine).

Game Boy Advance (mgba, 6.0) : fichiers .gba (ou en .zip / .7z). Le BIOS gba_bios.bin (dossier system/) est
  FACULTATIF : mgba en intègre un équivalent ; s'il est présent il est utilisé, s'il manque aucun avertissement.
  Sauvegardes .srm par jeu.
32X (picodrive, 6.0) : fichiers .32x (ou .bin reconnu par son en-tête). AUCUN BIOS à fournir : picodrive remplace le BIOS 32X par
  son propre code de démarrage (code original du core, aucune ROM Sega).
Mega CD (6.0) : le BIOS dépend de la région du disque et n'est jamais téléchargé : à vous de le déposer (system/,
  bios_CD_E.bin / bios_CD_U.bin / bios_CD_J.bin). Format conseillé : .chd ; .cue avec toutes ses pistes, .m3u (multi-disques).
Licences non embarquées (rien de plus dans THIRD-PARTY-DATA.txt) : mgba MPL-2.0 ; picodrive et genesis_plus_gx : licences
  non commerciales de leurs auteurs (cores téléchargés à la demande) ; DAT Redump téléchargé à la demande, il garde sa licence.
Données de test libres (outils de développement seulement, jamais distribuées) : gba-tests de jsmolka (MIT), 240p Test Suite
  mini et Sega CD (GPL-2.0), hexgl32x (MIT).

PlayStation et 3DO (7.0) : rendu logiciel seulement (pas d'OpenGL ni Vulkan).
  Cores (écran Cores, buildbot libretro, HTTPS, vérifiés) : PlayStation = pcsx_rearmed (GPL-2.0, par défaut, rapide),
  swanstation (GPL-3.0, rendu logiciel) et mednafen_psx / Beetle PSX (GPL-2.0, précis, plus lent), au choix dans
  « Core par système » ; 3DO = opera (licence LGPL modifiée, usage NON COMMERCIAL ; téléchargé à la demande, jamais redistribué).
  Contenus : PlayStation .cue (+ pistes) .chd .iso .pbp .m3u ; 3DO .cue .chd .iso. Rangez vos CD dans roms/psx/ et roms/3do/
  (un titre existe souvent sur plusieurs machines : un .chd hors dossier peut rester « non classé »). CD en .zip ou .7z : voir
  « Archives » plus haut.
  BIOS FACULTATIFS, fournis par vous, JAMAIS téléchargés, vérifiés par empreinte (écran Cores, « Importer un BIOS... »,
  dossier system/) : scph5500.bin (Japon), scph5501.bin (USA), scph5502.bin (Europe) pour la PlayStation ; panafz10.bin pour
  la 3DO. S'ils sont présents, ils sont préférés ; sinon le core utilise son remplaçant intégré, avec un avertissement
  unique et une compatibilité réduite : HLE de pcsx_rearmed (GPL-2.0), OpenBIOS (swanstation, mednafen_psx ; licence
  MIT, pcsx-redux/nugget), Opera Boot (core opera, GPL-2.0-only). Rien n'est extrait ni copié par emu-rust.
  Cartes mémoire : une par jeu (saves/<core>/<jeu>.srm), reprise automatique d'un core PlayStation à l'autre.
  Manette : pad numérique par défaut ; mode DualShock (sticks) réglable par jeu.
Licences non embarquées (rien de plus dans THIRD-PARTY-DATA.txt que les empreintes de BIOS) : DAT Redump téléchargé à la
  demande, il garde sa licence. Données de test libres (outils de développement seulement, jamais distribuées) :
  ps1-tests de JaCzekanski (MIT), 240p Test Suite PS1 (GPL-2.0). Aucun jeu ni BIOS commercial.

1. Alternative manuelle : télécharger un core (buildbot libretro officiel, puis dézipper)
------------------------------------------------------------------
Mega Drive (genesis_plus_gx) :
  Linux   : https://buildbot.libretro.com/nightly/linux/x86_64/latest/genesis_plus_gx_libretro.so.zip
  macOS   : https://buildbot.libretro.com/nightly/apple/osx/x86_64/latest/genesis_plus_gx_libretro.dylib.zip
  Windows : https://buildbot.libretro.com/nightly/windows/x86_64/latest/genesis_plus_gx_libretro.dll.zip
SNES : même chemin avec snes9x_libretro.{so,dylib,dll}.zip
Game Boy / Color : gambatte_libretro.*    NES : mesen_libretro.*    Master System / Game Gear : genesis_plus_gx_libretro.*

ROM de test libre (240p Test Suite 1.21, GPL-2.0 ; le .zip se charge directement) :
  https://sourceforge.net/projects/testsuite240p/files/OldFiles/Sega_Genesis-MegaDrive-SegaCD_MegaCD/240pSuite-GenesisMD-1.21.zip/download
ROM de test libre SNES (240p Test Suite SNES 1.02, GPL-2.0, même auteur) :
  https://sourceforge.net/projects/testsuite240p/files/OldFiles/SNES_SFC/240pSuite-SNES-1.02.zip/download

ROM de test libres (240p Test Suite mini, GPL-2.0, v0.23) :
  Game Boy : https://github.com/pinobatch/240p-test-mini/releases/download/v0.23/gb240p.gb
  NES      : https://github.com/pinobatch/240p-test-mini/releases/download/v0.23/240pee.nes
  Master System : https://github.com/haroldo-ok/sub-rescue/releases/download/v0.3/sub_rescue-0.3.zip (Sub Rescue, MIT)
  Game Gear     : https://github.com/joyrider3774/waternet/releases/download/v1.0/Waternet.Sega.Game.Gear.zip (Waternet, MIT)

Mega CD / Sega CD (genesis_plus_gx, 2.1) : disques .cue + .bin/.iso (ou .chd, .m3u). Le BIOS du Mega CD est commercial :
  il n'est jamais téléchargé, vous le déposez vous-même dans le dossier system/ (Réglages : dossier de données) sous le
  nom bios_CD_U.bin (USA, et région inconnue), bios_CD_E.bin (Europe) ou bios_CD_J.bin (Japon) ; le core choisit celui
  de la région du disque, l'application vérifie son empreinte avant le lancement.
Disque de test libre (240p Test Suite Sega CD 1.21, GPL-2.0, même auteur ; zip de 5,5 Mo, version USA .cue + .iso + 2 .wav) :
  https://sourceforge.net/projects/testsuite240p/files/OldFiles/Sega_Genesis-MegaDrive-SegaCD_MegaCD/240pSuite-SegaCD-1.21.zip/download
  (à dézipper : le .cue référence les autres fichiers par leur nom)

Le core et la ROM peuvent être n'importe où : on passe leur chemin en ligne de commande.

2. Lancer (ligne de commande)
-----------------------------
  Linux   : ./emu-rust --core ./genesis_plus_gx_libretro.so --rom ./240pSuite-GenesisMD-1.21.zip
  macOS   : ./emu-rust.app/Contents/MacOS/emu-rust --core ./genesis_plus_gx_libretro.dylib --rom ./240pSuite-GenesisMD-1.21.zip
  Windows : .\emu-rust-cli.exe --core .\genesis_plus_gx_libretro.dll --rom .\240pSuite-GenesisMD-1.21.zip
            (emu-rust.exe accepte les mêmes options mais n'affiche rien dans le terminal : voir plus haut)
  Aide    : emu-rust --help        Version : emu-rust --version        (Windows : emu-rust-cli.exe)

Données (config.toml, saves/, states/) : --data-dir DIR, sinon EMU_DATA_DIR, sinon :
  Linux ~/.local/share/emu-rust   macOS ~/Library/Application Support/emu-rust   Windows %APPDATA%\emu-rust\data

3. Touches par défaut (modifiables : menu Échap > Touches)
----------------------------------------------------------
  Directions main gauche : W A S D (touches physiques : Z Q S D sur un clavier AZERTY) ; les flèches marchent aussi.
  Boutons main droite : rangée du bas J K L, rangée du haut U I O.   Entrée = Start    Maj droite = Mode (Mega Drive) / Select
  Mega Drive (genesis_plus_gx, picodrive) : J / K / L = A / B / C    U / I / O = X / Y / Z (manette 6 boutons)
  Super Nintendo (snes9x, bsnes, mesen-s) : K = A (valider)    J = B    I = X    U = Y    O = L    L = R
  Master System / Game Gear : J = bouton 1    K = bouton 2    Entrée = Pause (SMS) / Start (GG)
  Game Boy / NES : K = A    J = B    Entrée = Start    Maj droite = Select
  Autre core : disposition SNES + E / R = L2 / R2    F / G = L3 / R3
  Échap = menu (pause)    Espace maintenu = avance rapide    P = pause    F5 = reset
  F2 / F4 = sauvegarder / charger l'état    F6 / F7 = emplacement -/+    F11 = plein écran    F3 = stats
  Sans touches F (portable où elles exigent Fn) : Ctrl+S / Ctrl+L = sauvegarder / charger l'état    Ctrl+, / Ctrl+. =
  emplacement -/+    Ctrl+F ou Alt+Entrée = plein écran    Ctrl+R = reset    Ctrl+I = stats
  Les touches enregistrées dans config.toml restent prioritaires sur ces dispositions.

4. Avertissements système (binaires non signés)
-----------------------------------------------
macOS (Gatekeeper) : après dézippage,
    xattr -dr com.apple.quarantine emu-rust.app
  (ou clic droit > Ouvrir, une fois). Même chose pour une .dylib téléchargée au navigateur :
    xattr -d com.apple.quarantine genesis_plus_gx_libretro.dylib
  Le double-clic sur l'app (sans argument) ouvre la bibliothèque.
  macOS 10.13 minimum (Intel) ; Mac d'essai : macOS 12.7.6 (Monterey).
Windows (SmartScreen) : « Informations complémentaires » > « Exécuter quand même ».
  Le core doit être une DLL 64 bits (x86_64).
Linux : dépendances (Debian/Ubuntu) :
    sudo apt install libasound2t64 libasound2-plugins libxkbcommon-x11-0 libgl1 libegl1 \
      libwayland-client0 libxcursor1 libxrandr2 libxi6 libudev1        (Ubuntu 22.04 : libasound2)
  Son sous WSLg : ~/.asoundrc contenant
    pcm.!default pulse
    ctl.!default pulse

Licence : MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE).
Licences des dépendances : THIRD-PARTY-LICENSES.html.
Données embarquées (empreintes de BIOS, libretro-database, CC-BY-SA-4.0 ; base de manettes
SDL_GameControllerDB, zlib) : THIRD-PARTY-DATA.txt.


==============================================
ENGLISH
==============================================

emu-rust - libretro frontend (personal use)
===========================================

No core, BIOS or game is provided. You provide the libretro core and the ROM.

0. Cores from the application
-----------------------------
With no argument, emu-rust opens the game library: set your ROM folder in Settings > Games, start the scan, then install the
cores from the Cores screen, or from the command line:
  emu-rust --install-core recommended      (also: --list-cores, --update-cores)
On Windows there are two executables: emu-rust.exe (interface, no console) and emu-rust-cli.exe (console: use it for
command-line commands, e.g. emu-rust-cli --install-core recommended, --help, --version, to see their output).
Cores are downloaded from the libretro buildbot (HTTPS), verified, and stored in the data folder (cores/). BIOS files
are never downloaded: the Cores screen shows the missing ones. Covers are off by default (turn them on in Settings > Covers).
The manual method below still works: --core accepts a path.
Archives: cartridges, floppy disks and DOS games can also be read from a .zip or a .7z (without password). A Mega CD,
PlayStation or 3DO CD in a .zip or .7z is extracted on first launch: a single CD per archive, 2 GiB at most.

0a. Log and terminal (7.5)
--------------------------
Log: "Log" button (window footer): recent messages and errors of the application, can be copied.
Terminal (Windows): Settings > Application > "Show the terminal (after restart)" opens a console with emu-rust.exe,
useful for troubleshooting; without this setting emu-rust.exe opens no terminal window.

0b. Atari ST (2.0)
------------------
Core: hatari (Cores screen). BIOS: EmuTOS 1.4 (GPL-2.0-or-later, free), offered and downloaded automatically by the
application (HTTPS, SHA-256 verified) as system/tos.img. No commercial Atari TOS is downloaded; a tos.img that you
placed yourself is never overwritten.
Floppy disks: .st .msa .stx .ipf .dim (or in a .zip / .7z), or .m3u for several disks (working copies: the original
stays intact).
Host key: Right Ctrl everywhere, macOS included (Right ⌘ can be set as a fallback). Alone: menu. With another key:
  S / L = save / load state   , / . = slot -/+   R = reset   P = pause   F = full screen
  I = stats   Space (held) = fast-forward   K = virtual keyboard   M = capture / release the mouse
  J = Keyboard / Joystick mode   D = next disk (also in the Disks menu)
Mouse: captured on the first click in the window; released by the host key (menu) or Host + M.
Under noVNC or WSLg capture is not available: the mouse stays free (use the virtual keyboard).

0c. Amiga (3.0)
---------------
Cores: puae (default; accurate, A500 to A4000 / CD32) and puae2021 (lighter, recommended on Intel Macs), Cores screen.
Floppy disks: .adf .adz .dms .ipf (read-only) .fdi, hard disks .hdf, WHDLoad .lha archives, the same in a .zip or .7z,
or .m3u for several disks (DF0, DF1, ...). Writes go to working copies: the original stays intact. Put your games in an
amiga/ folder of the library (the folder tells Amiga .ipf from Atari ST ones). The machine model is deduced from the
tags in the file name, e.g. (A1200) or (A500+), otherwise A500; adjustable per game.
Kickstart: never provided or downloaded (property of Cloanto / Commodore). Without a Kickstart, the core uses AROS, a
free ROM built into the core (limited compatibility: some games do not start). For better compatibility, import your
own: Cores screen or AROS dialog, "Import a Kickstart…" button; the application recognizes the file by its checksum and
installs it under the name the core expects (system/kick34005.A500, kick40068.A1200, ...). A replaced file is kept
(suffix .user-<date>). See also docs/bios-utilisateur.md (in French).
Keys: Left Alt / Right Alt = left / right Amiga. Host key: Right Ctrl (menu), as for the Atari ST.
Default input mode: Keyboard (mouse captured on the first click); Host + J switches to joystick.
The "ROM folder" button (library) opens the folder in the file manager; under Docker it shows the path of the
volume (/data/roms) and, if EMU_HOST_ROMS_DIR is set, the host folder mounted on it.
Licenses not embedded in the binary: AROS (AROS Public License 1.1) is provided by the puae and puae2021 cores
(GPL-2.0); the identification DATs (No-Intro, TOSEC, WHDLoad) are downloaded on demand from their repositories and
keep their own license. No ROM, Kickstart or Workbench is distributed with emu-rust.

0d. PC-DOS (4.0)
----------------
Core: dosbox_pure (Cores screen). Games: one folder per game, a .zip or a .7z in a dos/ folder of the library; folders
are copied into the cache (cache/dosbox_pure/, can be deleted: Settings > Storage > Clear DOS cache), the original stays
intact.
No commercial game or DOS system is provided or downloaded.
MIDI music (optional): GeneralUser GS 2.0.3 SoundFont, downloaded **only when you ask** (Cores screen, BIOS tab)
from https://raw.githubusercontent.com/mrbumpy409/GeneralUser-GS/684543d5e5efaef08d02be50dcda8d552478fa60/GeneralUser-GS.sf2
(HTTPS, SHA-256 verified), stored as system/GeneralUser-GS.sf2. License: "GeneralUser GS License v2.0" (S. Christian
Collins; free use, redistribution and modification allowed; not an OSI license),
https://github.com/mrbumpy409/GeneralUser-GS . It is neither packaged nor redistributed with emu-rust.
MT-32 / CM-32L: commercial Roland ROMs, to import yourself.
Licenses not embedded in the binary: dosbox_pure (GPL-2.0) is downloaded from the libretro buildbot and keeps its
license; the DOS.dat identification DAT (libretro-database, repository under CC-BY-SA-4.0; source
https://github.com/robloach/libretro-database-dos, with no license of its own) is downloaded on demand and is not
redistributed. The data in THIRD-PARTY-DATA.txt ("DOS" section of System.dat: MT-32 checksums) is unchanged.

0e. Amstrad CPC and Commodore 64 (5.0)
--------------------------------------
Cores (Cores screen, downloaded from the libretro buildbot, HTTPS, verified): cap32 (Amstrad CPC / GX4000, GPL-2.0);
vice_x64 (C64, GPL-2.0, default) and vice_x64sc (C64, more accurate but about 5 times slower: keep it for demos and
games with raster effects; can be installed from the Cores screen).
System ROMs: built into the cores, never extracted, copied or downloaded by emu-rust; no file to provide to start (the
Cores screen says "built into the core").
  CPC: "Amstrad has kindly given its permission for its copyrighted material to be redistributed but Amstrad retains
  its copyright." (part of the code is (c) Locomotive Software, CP/M (c) Digital Research; ROMs provided by cap32).
  C64: KERNAL, BASIC, CHARGEN and DOS 1541 (c) Commodore Business Machines, provided by the VICE core; license status
  uncertain (no known permission), used here for personal use.
JiffyDOS (commercial, optional): never provided. If you own it, import it (Cores screen, "Import a BIOS…"): the
application recognizes it by its checksum and installs it in system/vice/.
Content: CPC .dsk .cdt .voc .sna .cpr .zip .7z .m3u; C64 .d64 .d71 .d81 .g64 .nib .t64 .tap .prg .p00 .crt .zip .7z
.m3u.
Disk writes go to working copies (the original stays intact). Tapes: Tape menu (Play, Stop, Rewind); loading is
accelerated automatically when the core allows it.
Default input mode: Joystick (CPC and C64); Right Ctrl + J switches to Keyboard mode. Host key: Right Ctrl.
Identification databases (not embedded, downloaded on demand from libretro-database and keeping their license):
CPC = clean-cpc-db (MIT) then TOSEC; C64 = No-Intro. No commercial ROM, disk or tape is distributed.
Free test programs (development tools only): rpg-adventure (CPC, MIT), uberswap and Kidelyneen (C64, licenses of the
original repository), Wild Snake Boa (C64, license of the original repository).

Game Boy Advance (mgba, 6.0): .gba files (or in a .zip / .7z). The gba_bios.bin BIOS (system/ folder) is OPTIONAL:
  mgba has a built-in equivalent; if the file is there it is used, if it is missing there is no warning.
  .srm saves per game.
32X (picodrive, 6.0): .32x files (or .bin recognized by its header). NO BIOS to provide: picodrive replaces the 32X
  BIOS with its own startup code (original code of the core, no Sega ROM).
Mega CD (6.0): the BIOS depends on the region of the disc and is never downloaded: you put it there yourself (system/,
  bios_CD_E.bin / bios_CD_U.bin / bios_CD_J.bin). Advised format: .chd; .cue with all its tracks, .m3u (multi-disc).
Licenses not embedded (nothing more in THIRD-PARTY-DATA.txt): mgba MPL-2.0; picodrive and genesis_plus_gx:
  non-commercial licenses of their authors (cores downloaded on demand); Redump DAT downloaded on demand, it keeps its
  license.
Free test data (development tools only, never distributed): jsmolka's gba-tests (MIT), 240p Test Suite mini and Sega CD
  (GPL-2.0), hexgl32x (MIT).

PlayStation and 3DO (7.0): software rendering only (no OpenGL or Vulkan).
  Cores (Cores screen, libretro buildbot, HTTPS, verified): PlayStation = pcsx_rearmed (GPL-2.0, default, fast),
  swanstation (GPL-3.0, software rendering) and mednafen_psx / Beetle PSX (GPL-2.0, accurate, slower), to choose in
  "Core for each system"; 3DO = opera (modified LGPL license, NON-COMMERCIAL use; downloaded on demand, never
  redistributed).
  Content: PlayStation .cue (+ tracks) .chd .iso .pbp .m3u; 3DO .cue .chd .iso. Put your CDs in roms/psx/ and
  roms/3do/ (a title often exists on several machines: a .chd outside these folders may stay unclassified). CD in a
  .zip or .7z: see "Archives" above.
  OPTIONAL BIOS files, provided by you, NEVER downloaded, verified by checksum (Cores screen, "Import a BIOS…",
  system/ folder): scph5500.bin (Japan), scph5501.bin (USA), scph5502.bin (Europe) for the PlayStation; panafz10.bin
  for the 3DO. If present, they are preferred; otherwise the core uses its built-in replacement, with a one-time
  warning and reduced compatibility: pcsx_rearmed HLE (GPL-2.0), OpenBIOS (swanstation, mednafen_psx; MIT license,
  pcsx-redux/nugget), Opera Boot (opera core, GPL-2.0-only). emu-rust extracts and copies nothing.
  Memory cards: one per game (saves/<core>/<game>.srm), picked up automatically from one PlayStation core to another.
  Controller: digital pad by default; DualShock mode (sticks) adjustable per game.
Licenses not embedded (nothing more in THIRD-PARTY-DATA.txt than the BIOS checksums): Redump DAT downloaded on demand,
  it keeps its license. Free test data (development tools only, never distributed): JaCzekanski's ps1-tests (MIT),
  240p Test Suite PS1 (GPL-2.0). No commercial game or BIOS.

1. Manual alternative: download a core (official libretro buildbot, then unzip)
-------------------------------------------------------------------------------
Mega Drive (genesis_plus_gx):
  Linux   : https://buildbot.libretro.com/nightly/linux/x86_64/latest/genesis_plus_gx_libretro.so.zip
  macOS   : https://buildbot.libretro.com/nightly/apple/osx/x86_64/latest/genesis_plus_gx_libretro.dylib.zip
  Windows : https://buildbot.libretro.com/nightly/windows/x86_64/latest/genesis_plus_gx_libretro.dll.zip
SNES: same path with snes9x_libretro.{so,dylib,dll}.zip
Game Boy / Color: gambatte_libretro.*    NES: mesen_libretro.*    Master System / Game Gear: genesis_plus_gx_libretro.*

Free test ROM (240p Test Suite 1.21, GPL-2.0; the .zip loads directly):
  https://sourceforge.net/projects/testsuite240p/files/OldFiles/Sega_Genesis-MegaDrive-SegaCD_MegaCD/240pSuite-GenesisMD-1.21.zip/download
Free SNES test ROM (240p Test Suite SNES 1.02, GPL-2.0, same author):
  https://sourceforge.net/projects/testsuite240p/files/OldFiles/SNES_SFC/240pSuite-SNES-1.02.zip/download

Free test ROMs (240p Test Suite mini, GPL-2.0, v0.23):
  Game Boy : https://github.com/pinobatch/240p-test-mini/releases/download/v0.23/gb240p.gb
  NES      : https://github.com/pinobatch/240p-test-mini/releases/download/v0.23/240pee.nes
  Master System : https://github.com/haroldo-ok/sub-rescue/releases/download/v0.3/sub_rescue-0.3.zip (Sub Rescue, MIT)
  Game Gear     : https://github.com/joyrider3774/waternet/releases/download/v1.0/Waternet.Sega.Game.Gear.zip (Waternet, MIT)

Mega CD / Sega CD (genesis_plus_gx, 2.1): .cue + .bin/.iso discs (or .chd, .m3u). The Mega CD BIOS is commercial: it
  is never downloaded, you put it yourself in the system/ folder (Settings: data folder) as bios_CD_U.bin (USA, and
  unknown region), bios_CD_E.bin (Europe) or bios_CD_J.bin (Japan); the core picks the one for the region of the disc,
  and the application verifies its checksum before launch.
Free test disc (240p Test Suite Sega CD 1.21, GPL-2.0, same author; 5.5 MB zip, USA version .cue + .iso + 2 .wav):
  https://sourceforge.net/projects/testsuite240p/files/OldFiles/Sega_Genesis-MegaDrive-SegaCD_MegaCD/240pSuite-SegaCD-1.21.zip/download
  (unzip it first: the .cue refers to the other files by name)

The core and the ROM can be anywhere: pass their paths on the command line.

2. Run (command line)
---------------------
  Linux   : ./emu-rust --core ./genesis_plus_gx_libretro.so --rom ./240pSuite-GenesisMD-1.21.zip
  macOS   : ./emu-rust.app/Contents/MacOS/emu-rust --core ./genesis_plus_gx_libretro.dylib --rom ./240pSuite-GenesisMD-1.21.zip
  Windows : .\emu-rust-cli.exe --core .\genesis_plus_gx_libretro.dll --rom .\240pSuite-GenesisMD-1.21.zip
            (emu-rust.exe accepts the same options but shows nothing in the terminal: see above)
  Help    : emu-rust --help        Version : emu-rust --version        (Windows: emu-rust-cli.exe)

Data (config.toml, saves/, states/): --data-dir DIR, otherwise EMU_DATA_DIR, otherwise:
  Linux ~/.local/share/emu-rust   macOS ~/Library/Application Support/emu-rust   Windows %APPDATA%\emu-rust\data

3. Default keys (can be changed: Esc menu > Key bindings)
---------------------------------------------------------
  Directions, left hand: W A S D (physical keys: Z Q S D on an AZERTY keyboard); the arrow keys work too.
  Buttons, right hand: bottom row J K L, top row U I O.   Enter = Start    Right Shift = Mode (Mega Drive) / Select
  Mega Drive (genesis_plus_gx, picodrive): J / K / L = A / B / C    U / I / O = X / Y / Z (6-button controller)
  Super Nintendo (snes9x, bsnes, mesen-s): K = A (confirm)    J = B    I = X    U = Y    O = L    L = R
  Master System / Game Gear: J = button 1    K = button 2    Enter = Pause (SMS) / Start (GG)
  Game Boy / NES: K = A    J = B    Enter = Start    Right Shift = Select
  Other core: SNES layout + E / R = L2 / R2    F / G = L3 / R3
  Esc = menu (pause)    Space held = fast-forward    P = pause    F5 = reset
  F2 / F4 = save / load state    F6 / F7 = slot -/+    F11 = full screen    F3 = stats
  Without F keys (laptops where they need Fn): Ctrl+S / Ctrl+L = save / load state    Ctrl+, / Ctrl+. =
  slot -/+    Ctrl+F or Alt+Enter = full screen    Ctrl+R = reset    Ctrl+I = stats
  Keys saved in config.toml take precedence over these layouts.

4. System warnings (unsigned binaries)
--------------------------------------
macOS (Gatekeeper): after unzipping,
    xattr -dr com.apple.quarantine emu-rust.app
  (or right-click > Open, once). Same for a .dylib downloaded with a browser:
    xattr -d com.apple.quarantine genesis_plus_gx_libretro.dylib
  Double-clicking the app (without argument) opens the library.
  macOS 10.13 minimum (Intel); test Mac: macOS 12.7.6 (Monterey).
Windows (SmartScreen): "More info" > "Run anyway".
  The core must be a 64-bit (x86_64) DLL.
Linux: dependencies (Debian/Ubuntu):
    sudo apt install libasound2t64 libasound2-plugins libxkbcommon-x11-0 libgl1 libegl1 \
      libwayland-client0 libxcursor1 libxrandr2 libxi6 libudev1        (Ubuntu 22.04: libasound2)
  Sound under WSLg: ~/.asoundrc containing
    pcm.!default pulse
    ctl.!default pulse

License: MIT OR Apache-2.0 (LICENSE-MIT, LICENSE-APACHE).
Dependency licenses: THIRD-PARTY-LICENSES.html.
Embedded data (BIOS checksums, libretro-database, CC-BY-SA-4.0; SDL_GameControllerDB controller database, zlib):
THIRD-PARTY-DATA.txt.
