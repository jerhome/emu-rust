# emu-rust

Version anglaise : [README.en.md](README.en.md)

Lecteur de jeux rétro pour Windows, macOS Intel et Linux, écrit en Rust. Il range vos jeux dans une bibliothèque avec
jaquettes et lance chacun avec le bon émulateur. L'émulation est faite par des cores
[libretro](https://www.libretro.com/) existants, que l'application installe pour vous. Projet à usage personnel,
interface en français et en anglais.

**Version stable : 8.5.0** ([télécharger](../../releases/latest) · [nouveautés](CHANGELOG.md) · [manuel](docs/manuel.md))

L'application ne télécharge **jamais** de jeu ni de BIOS commercial : fournissez vos propres fichiers.

## Installer

| Système | Fichier de la [release](../../releases/latest) | Premier lancement |
|---|---|---|
| Windows | `…-windows-x86_64.zip` | décompresser, ouvrir `emu-rust.exe` ; si SmartScreen bloque : « Informations complémentaires », puis « Exécuter quand même » |
| macOS Intel | `…-macos-x86_64.zip` | décompresser, puis dans un terminal : `xattr -dr com.apple.quarantine emu-rust.app` |
| Linux | `…-linux-x86_64.tar.gz` | décompresser, lancer `emu-rust` (paquets nécessaires dans les notes de la release) |
| Docker | image `ghcr.io/jerhome/emu-rust` | voir [Docker](#docker) |

Les programmes ne sont pas signés, d'où ces avertissements. Empreintes à vérifier : `SHA256SUMS.txt`, dans la release.
Détails : [packaging/README.txt](packaging/README.txt).

## Jouer

1. Au premier lancement, suivez l'assistant et installez les cores recommandés.
2. Copiez vos jeux dans `roms/`, un sous-dossier par système (tableau ci-dessous). S'ils sont en vrac, **Réglages**,
   **Ranger les ROMs…** propose un rangement, avec aperçu et annulation.
3. Cliquez sur **Scanner**, choisissez un jeu, puis Entrée.

En jeu : **Échap** ouvre le menu, **F2** sauvegarde l'état, **F4** le recharge. Sur les ordinateurs (Atari ST, Amiga…),
le clavier sert au jeu : les raccourcis passent par **Ctrl droit**.

## Systèmes

| Système | Pris en charge | Dossier dans `roms/` | Core par défaut | Fichier d'origine (BIOS) |
|---|---|---|---|---|
| Mega Drive | oui | `megadrive` | genesis_plus_gx | aucun |
| Master System, Game Gear | oui | `mastersystem`, `gamegear` | genesis_plus_gx | aucun |
| Super Nintendo | oui | `snes` | snes9x | aucun |
| NES | oui | `nes` | mesen | aucun |
| Game Boy, Game Boy Color | oui | `gb`, `gbc` | gambatte | aucun |
| Game Boy Advance | oui | `gba` | mgba | facultatif |
| 32X | oui | `32x` | picodrive | aucun |
| Mega CD | oui | `megacd` | genesis_plus_gx | **à fournir** |
| Mega CD 32X | oui | `megacd` | picodrive | **à fournir** (celui du Mega CD) |
| PlayStation | oui | `psx` | pcsx_rearmed | facultatif, conseillé |
| 3DO | oui | `3do` | opera | facultatif, conseillé |
| Atari ST | oui | `atarist` | hatari | EmuTOS, libre, téléchargé |
| Amiga | oui | `amiga` | puae | Kickstart facultatif, conseillé |
| PC MS-DOS | oui | `dos` | dosbox_pure | aucun |
| Amstrad CPC | oui | `cpc` | cap32 | aucun |
| Commodore 64 | oui | `c64` | vice_x64 | aucun |
| PC Engine CD | à ajouter, non testé | créé à l'ajout | à choisir | **à fournir** |
| Amiga CD32 | à ajouter, non testé | créé à l'ajout | puae | **à fournir** (Kickstart du CD32) |
| Neo Geo CD | à ajouter, non testé | créé à l'ajout | neocd | **à fournir** |
| Arcade : Neo Geo | à ajouter, non testé | `arcade` | FinalBurn Neo | **à fournir** |
| Arcade : CPS2 | à ajouter, non testé | `arcade` | FinalBurn Neo | aucun |
| Arcade : autres bornes | à ajouter, non testé | `arcade` | FinalBurn Neo ou MAME 2003-Plus | selon le jeu |
| Sharp X68000 | prévu en 8.6 | — | px68k | **à fournir** |
| Macintosh 68k | prévu en 8.6 | — | minivmac | **à fournir** |
| Thomson TO7/MO5/TO8 | prévu en 8.6 | — | theodore | aucun |
| ZX Spectrum | prévu en 8.6 | — | fuse | aucun |
| Apple II | prévu en 8.6 | — | applewin | aucun |
| Atari 800 | prévu en 8.6 | — | atari800 | aucun |
| ZX81 | prévu en 8.6 | — | 81 | aucun |
| MSX, MSX2 | prévu en 8.6 | — | bluemsx | facultatif, conseillé |
| NEC PC-88 | prévu en 8.6 | — | quasi88 | **à fournir** |
| NEC PC-98 | prévu en 8.6 | — | np2kai | facultatif, conseillé |
| FM Towns | prévu en 8.6 | — | geartowns | **à fournir** |
| Philips CD-i | prévu en 8.6 | — | same_cdi | **à fournir** |
| VIC-20 | prévu en 8.6 | — | vice_xvic | aucun |
| Commodore 128 | prévu en 8.6 | — | vice_x128 | aucun |
| BBC Micro | prévu en 8.6 | — | b2 | aucun |
| Nintendo 64 | prévu en 11.1 | — | mupen64plus_next | aucun |
| Dreamcast | prévu en 11.2 | — | flycast | facultatif, à vérifier |
| PSP | prévu en 11.4 | — | ppsspp | aucun, à vérifier |
| Saturn | prévu en 11.4 | — | à choisir | à préciser |

Pour les systèmes prévus, le core et les fichiers à fournir peuvent encore changer.

**Autres machines** : l'écran **Cores** permet d'ajouter des systèmes libretro à cartouches, comme l'Atari Lynx, ou à CD,
comme les trois machines « à ajouter » du tableau. Ils sont marqués « non testé », sans garantie.

**Archives** : un jeu peut rester dans son `.zip` ou son `.7z`. Un CD Mega CD, PlayStation ou 3DO est extrait au premier
lancement : un seul CD par archive, 2 Gio au plus. Limites et détails : [manuel](docs/manuel.md#cd-dans-une-archive).

## Manettes

Le clavier marche partout. Une manette mal reconnue se configure une fois dans **Réglages**, **Manettes**, et
l'application s'en souvient.

| Manette | Prise en charge | Essayée |
|---|---|---|
| PlayStation 4 (DualShock 4) | reconnue d'office ; **PS** = touche de raccourci | Windows, macOS |
| USB type Super Nintendo | à configurer une fois ; **Select** = touche de raccourci | macOS ; Windows, après configuration |
| Xbox, 8BitDo et autres manettes de la base SDL | reconnues d'office | non |

## Feuille de route

| Version | Contenu | État |
|---|---|---|
| 8.0, 8.1 | Supports de stockage archivés/compressés | livrées |
| 8.2 | Interface en anglais, pas d'autre langue prévue pour le moment | livrée |
| 8.3 | Confort au quotidien : écrans moins denses (onglets, volet repliable), jaquettes mieux trouvées, fiche « Infos » d'un jeu | livrée |
| 8.4 | Machines à CD. Essayées : PC Engine CD, Amiga CD32, Neo Geo CD | livrée |
| 8.5 | Arcade, avec FinalBurn Neo et MAME 2003-Plus. Essayés : Metal Slug 3, Street Fighter Alpha 2, OutRun, 1942 | livrée |
| 8.6 | Ordinateurs, clavier et souris. Quinze machines prévues (tableau des systèmes), dont Macintosh, ZX Spectrum, Apple II, MSX2 et PC-98 | en cours |
| 9.0 | Image disque prête à démarrer pour Raspberry Pi (Linux ARM) ([ticket #40](../../issues/40)) | prévue |
| 10.0 | Édition web (WASM) et mobile, limitée aux machines 8 et 16 bits | à l'étude |
| 11.0 | Rendu matériel (cores 3D) | prévue |

Historique des versions : [CHANGELOG.md](CHANGELOG.md). Détail et versions suivantes : [docs/roadmap.md](docs/roadmap.md).

## Docker

Depuis la racine du dépôt :

| Hôte | Commande |
|---|---|
| Windows + WSL2 (WSLg) | `docker compose -f docker/compose.yaml up --build emu-wslg` |
| Linux (X11) | `docker compose -f docker/compose.yaml up --build emu-x11` |
| N'importe lequel, dans le navigateur (sans son) | `docker compose -f docker/compose.yaml up --build emu-novnc` puis <http://localhost:6080/vnc.html> |

Les données (cores, BIOS, jeux, sauvegardes, jaquettes) sont dans le volume Docker `emu-rust_emu-data`.
Détails (placer un core et un jeu, tester le son) : [docker/README.md](docker/README.md).

## Développement

```bash
cargo run -p emu-app       # lancer l'application
bash scripts/check.sh      # vérification complète : fmt, clippy (Linux et Windows), tests
```

Sous Windows, `emu-rust-cli.exe` sert à la ligne de commande (`.\emu-rust-cli.exe --help`). Décisions
d'architecture : [docs/adr/](docs/adr/).

## Licence

Au choix : [MIT](LICENSE-MIT) ou [Apache-2.0](LICENSE-APACHE). Les cores libretro ne sont pas distribués avec ce dépôt :
chacun garde sa propre licence.

Données embarquées : `crates/emu-assets/data/firmware.toml` (empreintes md5 de BIOS) est dérivé de
[libretro-database](https://github.com/libretro/libretro-database) (`System.dat`, contributeurs de libretro-database),
sous licence [CC-BY-SA-4.0](https://creativecommons.org/licenses/by-sa/4.0/) ; ce fichier reste sous la même licence.
Attribution complète : `packaging/THIRD-PARTY-DATA.txt`.
