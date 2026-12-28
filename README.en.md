# emu-rust

French version: [README.md](README.md)

A retro game player for Windows, Intel macOS and Linux, written in Rust. It organizes your games into a library with
covers and launches each one with the right emulator. Emulation is done by existing
[libretro](https://www.libretro.com/) cores, which the application installs for you. A personal project, with an
interface in English and French.

**Stable version: 8.6.0** ([download](../../releases/latest) · [what's new](CHANGELOG.md) (in French) ·
[manual](docs/manuel.en.md))

The application **never** downloads a commercial game or BIOS: provide your own files.

## Install

| System | File from the [release](../../releases/latest) | First launch |
|---|---|---|
| Windows | `…-windows-x86_64.zip` | unzip, open `emu-rust.exe`; if SmartScreen blocks it: "More info", then "Run anyway" |
| Intel macOS | `…-macos-x86_64.zip` | unzip, then in a terminal: `xattr -dr com.apple.quarantine emu-rust.app` |
| Linux | `…-linux-x86_64.tar.gz` | extract, run `emu-rust` (required packages are listed in the release notes) |
| Docker | image `ghcr.io/jerhome/emu-rust` | see [Docker](#docker) |

The programs are not signed, hence these warnings. Checksums to verify: `SHA256SUMS.txt`, in the release.
Details: [packaging/README.txt](packaging/README.txt).

## Play

1. On first launch, follow the setup wizard and install the recommended cores.
2. Copy your games into `roms/`, one subfolder per system (table below). If they are all mixed together, **Settings**,
   **Organize ROMs…** suggests how to sort them, with a preview and undo.
3. Click **Scan**, choose a game, then press Enter.

In game: **Esc** opens the menu, **F2** saves the state, **F4** loads it. On computers (Atari ST, Amiga…), the keyboard
belongs to the game: shortcuts go through **Right Ctrl**.

## Systems

| System | Supported | Folder in `roms/` | Default core | Original file (BIOS) |
|---|---|---|---|---|
| Mega Drive | yes | `megadrive` | genesis_plus_gx | none |
| Master System, Game Gear | yes | `mastersystem`, `gamegear` | genesis_plus_gx | none |
| Super Nintendo | yes | `snes` | snes9x | none |
| NES | yes | `nes` | mesen | none |
| Game Boy, Game Boy Color | yes | `gb`, `gbc` | gambatte | none |
| Game Boy Advance | yes | `gba` | mgba | optional |
| 32X | yes | `32x` | picodrive | none |
| Mega CD | yes | `megacd` | genesis_plus_gx | **you provide it** |
| Mega CD 32X | yes | `megacd` | picodrive | **you provide it** (the Mega CD one) |
| PlayStation | yes | `psx` | pcsx_rearmed | optional, advised |
| 3DO | yes | `3do` | opera | optional, advised |
| Atari ST | yes | `atarist` | hatari | EmuTOS, free, downloaded |
| Amiga | yes | `amiga` | puae | Kickstart optional, advised |
| PC MS-DOS | yes | `dos` | dosbox_pure | none |
| Amstrad CPC | yes | `cpc` | cap32 | none |
| Commodore 64 | yes | `c64` | vice_x64 | none |
| PC Engine CD | to be added, manually pre-tested | created when added | to be chosen | **you provide it** |
| Amiga CD32 | to be added, manually pre-tested | created when added | puae | **you provide it** (CD32 Kickstart) |
| Neo Geo CD | to be added, manually pre-tested | created when added | neocd | **you provide it** |
| Arcade: Neo Geo | to be added, manually pre-tested | `arcade` | FinalBurn Neo | **you provide it** |
| Arcade: CPS2 | to be added, manually pre-tested | `arcade` | FinalBurn Neo | none |
| Arcade: other boards | to be added, manually pre-tested | `arcade` | FinalBurn Neo or MAME 2003-Plus | depends on the game |
| Sharp X68000 | to be added, manually pre-tested | created when added | px68k | **you provide it** |
| Macintosh 68k | to be added, manually pre-tested | created when added | minivmac | **you provide it** |
| Thomson TO7/MO5/TO8 | to be added, manually pre-tested | created when added | theodore | none |
| ZX Spectrum | to be added, automatically pre-tested | created when added | fuse | none |
| Apple II | to be added, manually pre-tested | created when added | applewin | none |
| Atari 800 | to be added, automatically pre-tested | created when added | atari800 | none |
| ZX81 | to be added, automatically pre-tested | created when added | 81 | none |
| MSX, MSX2 | to be added, MSX2 automatically pre-tested | created when added | fmsx or bluemsx | optional, advised |
| NEC PC-88 | to be added, automatically pre-tested | created when added | quasi88 | **you provide it** |
| NEC PC-98 | to be added, automatically pre-tested | created when added | np2kai | optional, advised |
| FM Towns | to be added, automatically pre-tested | created when added | geartowns | **you provide it** |
| Philips CD-i | to be added, automatically pre-tested | created when added | same_cdi | **you provide it** |
| VIC-20 | to be added, automatically pre-tested | created when added | vice_xvic | none |
| Commodore 128 | to be added, automatically pre-tested | created when added | vice_x128 | none |
| BBC Micro | to be added, automatically pre-tested | created when added | b2 | none |
| Nintendo 64 | planned for 11.2 | — | mupen64plus_next | none |
| Dreamcast | planned for 11.1 | — | flycast | optional, to be checked |
| PSP | planned for 11.3 | — | ppsspp | none, to be checked |
| Saturn | planned for 11.3 | — | to be chosen | to be specified |

The "to be added" systems are added from the **Cores** screen. "Manually pre-tested": tried for real with one
game or more. "Automatically pre-tested": checked by tests, not by playing. For planned systems, the core and the files to
provide may still change.

**Other machines**: the **Cores** screen also lets you add other libretro systems, with cartridges (such as the Atari Lynx,
manually pre-tested), with CDs, or computers. Without a label, they are marked "untested", with no guarantee.

**Archives**: a game can stay in its `.zip` or `.7z`. A Mega CD, PlayStation or 3DO CD is extracted on first launch:
a single CD per archive, 2 GiB at most. Limits and details: [manual](docs/manuel.en.md).

## Controllers

The keyboard works everywhere. A controller that is not recognized properly is set up once in **Settings**,
**Controller**, and the application remembers it.

| Controller | Support | Tested |
|---|---|---|
| PlayStation 4 (DualShock 4) | recognized out of the box; **PS** = shortcut button | Windows, macOS |
| Super Nintendo-style USB | set up once; **Select** = shortcut button | macOS; Windows, after setup |
| Xbox, 8BitDo and other controllers in the SDL database | recognized out of the box | no |

## Roadmap

| Version | Content | Status |
|---|---|---|
| 8.0, 8.1 | Archived/compressed storage media | released |
| 8.2 | Interface in English; no other language planned for now | released |
| 8.3 | Everyday comfort: less dense screens (tabs, collapsible panel), better cover matching, an "Info" sheet for each game | released |
| 8.4 | CD machines. Tested: PC Engine CD, Amiga CD32, Neo Geo CD | released |
| 8.5 | Arcade, with FinalBurn Neo and MAME 2003-Plus. Tested: Metal Slug 3, Street Fighter Alpha 2, OutRun, 1942 | released |
| 8.6 | Computers, keyboard and mouse. Fifteen machines (see the systems table). Tested: Macintosh, Sharp X68000, Thomson, Apple II | released |
| 9.0 | Ready-to-boot disk image for Raspberry Pi (Linux ARM) ([issue #40](../../issues/40)) | planned |
| 10.0 | Web (WASM) and mobile edition, limited to 8- and 16-bit machines | under study |
| 11.0 | Hardware rendering (3D cores) | planned |

Version history: [CHANGELOG.md](CHANGELOG.md). Details and later versions: [docs/roadmap.md](docs/roadmap.md)
(both in French).

## Docker

From the repository root:

| Host | Command |
|---|---|
| Windows + WSL2 (WSLg) | `docker compose -f docker/compose.yaml up --build emu-wslg` |
| Linux (X11) | `docker compose -f docker/compose.yaml up --build emu-x11` |
| Any, in the browser (no sound) | `docker compose -f docker/compose.yaml up --build emu-novnc` then <http://localhost:6080/vnc.html> |

Data (cores, BIOS, games, saves, covers) lives in the Docker volume `emu-rust_emu-data`.
Details (placing a core and a game, testing sound): [docker/README.md](docker/README.md) (in French).

## Development

```bash
cargo run -p emu-app       # run the application
bash scripts/check.sh      # full check: fmt, clippy (Linux and Windows), tests
```

On Windows, `emu-rust-cli.exe` is for the command line (`.\emu-rust-cli.exe --help`). Architecture decisions:
[docs/adr/](docs/adr/) (in French).

## License

Your choice of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The libretro cores are not distributed with this
repository: each one keeps its own license.

Embedded data: `crates/emu-assets/data/firmware.toml` (BIOS md5 checksums) is derived from
[libretro-database](https://github.com/libretro/libretro-database) (`System.dat`, libretro-database contributors),
under the [CC-BY-SA-4.0](https://creativecommons.org/licenses/by-sa/4.0/) license; that file stays under the same
license. Full attribution: `packaging/THIRD-PARTY-DATA.txt`.
