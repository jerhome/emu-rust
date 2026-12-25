# emu-rust

Lecteur de jeux rétro pour Windows, macOS Intel et Linux, écrit en Rust. Il range vos jeux dans une bibliothèque avec
jaquettes et lance chacun avec le bon émulateur. L'émulation est faite par des cores
[libretro](https://www.libretro.com/) existants, que l'application installe pour vous. Projet à usage personnel,
interface en français.

**Version stable : 8.1.1** ([télécharger](../../releases/latest) · [nouveautés](CHANGELOG.md) · [manuel](docs/manuel.md))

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

## Systèmes pris en charge

| Système | Dossier dans `roms/` | Core par défaut | Fichier d'origine (BIOS) |
|---|---|---|---|
| Mega Drive | `megadrive` | genesis_plus_gx | aucun |
| Master System, Game Gear | `mastersystem`, `gamegear` | genesis_plus_gx | aucun |
| Super Nintendo | `snes` | snes9x | aucun |
| NES | `nes` | mesen | aucun |
| Game Boy, Game Boy Color | `gb`, `gbc` | gambatte | aucun |
| Game Boy Advance | `gba` | mgba | facultatif |
| 32X | `32x` | picodrive | aucun |
| Mega CD | `megacd` | genesis_plus_gx | **à fournir** |
| Mega CD 32X | `megacd` | picodrive | **à fournir** (celui du Mega CD) |
| PlayStation | `psx` | pcsx_rearmed | facultatif, conseillé |
| 3DO | `3do` | opera | facultatif, conseillé |
| Atari ST | `atarist` | hatari | EmuTOS, libre, téléchargé |
| Amiga | `amiga` | puae | Kickstart facultatif, conseillé |
| PC MS-DOS | `dos` | dosbox_pure | aucun |
| Amstrad CPC | `cpc` | cap32 | aucun |
| Commodore 64 | `c64` | vice_x64 | aucun |

**Autres machines** : l'écran **Cores** permet d'ajouter des systèmes libretro à cartouches, comme l'Atari Lynx. Ils
sont marqués « non testé », sans garantie.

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
| 8.2 | Interface en anglais, pas d'autre langue prévue pour le moment | prévue |
| 8.3 | Confort au quotidien : écrans moins denses (onglets, volet repliable), jaquettes mieux trouvées, fiche « Infos » d'un jeu | prévue |
| 8.4 | Machines à CD. Prévues aux essais : PC Engine CD, Amiga CD32, Neo Geo CD | prévue |
| 8.5 | Arcade. Prévus aux essais : FinalBurn Neo (Neo Geo, CPS2), MAME 2003-Plus | prévue |
| 8.6 | Ordinateurs. Prévus aux essais : Sharp X68000, Macintosh 68k, Thomson, Oric, ZX Spectrum, Apple II, Atari 800 | prévue |
| 9.0 | Rendu matériel (cores 3D) | prévue |
| 10.0 | Édition web, dans le navigateur (WASM), limitée aux machines 8 et 16 bits | prévue |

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
