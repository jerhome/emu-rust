# emu-rust — Instructions projet

Frontend **libretro** écrit en Rust : il charge des cores libretro existants (`.so`/`.dylib`/`.dll`) et fournit
image, son, entrées, bibliothèque de jeux, téléchargements (cores, BIOS libres, covers). Usage **personnel**.
Feuille de route : `docs/roadmap.md`. **En début de session, lire `docs/reprise.md`** (état et prochaines tâches ;
la mémoire de Claude est locale à chaque machine) et le mettre à jour en fin de session. Décisions d'architecture : `docs/adr/` (elles font autorité).
Vocabulaire de nos échanges : `docs/glossaire.md`.

Conventions communes de mes projets Rust : `../agents-home/docs/rust/CONVENTIONS.md` (Home Repo `../agents-home`,
lis son `AGENTS.md`). En cas de conflit, ce fichier et les ADR du repo priment.

## Contraintes non négociables

- **Pas de cores maison** : l'émulation est faite par les cores libretro (ADR 0001).
- **Aucun téléchargement de ROM ou de BIOS commercial.** Seulement : cores libretro, BIOS libres (EmuTOS ; AROS est intégré au core puae),
  covers/métadonnées, ROMs du domaine public ou homebrew, SoundFont libre GeneralUser GS (sur action, 4.0). L'utilisateur fournit le reste ; l'app vérifie les hashes (ADR 0005).
- **`unsafe`** interdit sauf dans `emu-libretro` et `emu-runtime` ; chaque bloc `unsafe` a un commentaire `// SAFETY:`.
- **Cibles** : image Docker (WSLg / X11 / Wayland / noVNC), puis Linux, Windows, macOS **Intel** (`x86_64-apple-darwin`,
  OpenGL ≤ 4.1). Code spécifique OS via `#[cfg(...)]`.
  Mac de test de l'utilisateur, modeste : MacBook Pro 13" début 2015 (`MacBookPro12,1`), i5-5257U 2,7 GHz
  2 cœurs / 4 threads, 8 Go DDR3, Intel Iris 6100 (OpenGL 4.1 max, 1,5 Go partagés), macOS 12.7.6 ; capot fermé
  sur écran externe **1920×1080 à 60 Hz** ; sortie audio **44,1 kHz** ; SSD presque plein (~15 Go libres).
  Réglages par défaut légers ; ne pas exiger plus que cette machine.
  PC Windows de test (bureau) : portable **Intel Iris Xe** (CPU basse consommation), **OpenGL 3.3** sous Windows,
  Vulkan mal supporté (valider Vulkan par lavapipe en test) ; WSL2 + Docker (WSLg : OpenGL via Mesa d3d12).
  Détails à compléter (modèle CPU, RAM, disque, version de Windows, ressources WSL2).
- **Entrées** : clavier d'abord ; manette PS4 (DualShock 4) plus tard. Ne jamais coder en dur une hypothèse « clavier seulement ».
- **Pas d'OpenSSL** : `rustls` partout.
- **Secrets** (identifiants ScreenScraper, clés IGDB) : jamais en dur, jamais loggés, jamais commités ; fichier de config en `600`.
- **Commentaires** en anglais, uniquement quand ils apportent quelque chose (invariant, raison d'un choix, piège).
- Économie de tokens : lire uniquement les fichiers nécessaires.

## Environnement de développement

Claude tourne dans un conteneur **sans écran, sans son, sans `/dev/input`**. Il a un démon Docker
dédié (service `dind`, `DOCKER_HOST` déjà réglé), séparé de celui de l'hôte.

- Tests : headless (empreintes d'images, WAV) ; captures d'interface via `Xvfb` (installé).
- Docker : les images se construisent et se testent en headless ici (dind) ; l'essai réel (WSLg, son, clavier)
  est fait par **l'utilisateur** sur son hôte (Windows + WSL2). Disque limité : `docker image prune` après usage.
- Pas de build macOS possible ici ; Windows plus tard par cross-compilation.
- **Vérification complète** : `ovh-other auto -C <worktree> -- 'bash scripts/check.sh'` (une étape : `bash scripts/check.sh clippy` ; un crate, pendant l'écriture : `-p emu-ui test -- <filtre>` ; `--keep-going`). Le script charge l'environnement (udev ou sysroot) et fixe `CARGO_TARGET_DIR=<worktree>/target`.
- On travaille dans le worktree indiqué par la consigne, jamais dans un autre.

## Architecture (workspace Cargo)

```text
crates/
├── emu-libretro   # FFI libretro : chargement dynamique, callbacks d'environnement, savestates
├── emu-runtime    # boucle d'émulation, vidéo GL, audio, entrées, timing
├── emu-library    # scan ROMs, hash CRC32/SHA1, identification (DAT / libretro-database), SQLite
├── emu-assets     # téléchargements : cores (buildbot), BIOS libres, covers (3 sources)
├── emu-ui         # interface egui
└── emu-app        # binaire `emu-rust` : assemblage, config, CLI
```

Dépendances autorisées : `emu-app → emu-ui → (emu-runtime, emu-library, emu-assets)` ; `emu-runtime → emu-libretro`.
`emu-libretro`, `emu-library` et `emu-assets` ne dépendent d'aucun autre crate du workspace.

## Commandes

- Vérification complète : `bash scripts/check.sh` (fmt, clippy Linux et Windows, tests), via `ovh-other auto` (voir plus haut)
- Lancer : `cargo run -p emu-app`

## Répartition des agents (`.claude/agents/`)

| Agent | Périmètre |
|---|---|
| `architecte` | ADR, interfaces publiques entre crates, découpage des tâches. Pas de code applicatif. |
| `libretro-ffi` | `crates/emu-libretro` |
| `runtime-av` | `crates/emu-runtime` |
| `library-assets` | `crates/emu-library`, `crates/emu-assets` |
| `ui` | `crates/emu-ui`, `crates/emu-app` |
| `platform-build` | `docker/`, `scripts/`, CI, packaging |
| `qa-systems` | `tests/` (données), `crates/*/tests/` (intégration), configs par système, vérification complète, captures Xvfb |
| `reviewer` | lecture seule : `unsafe`, sécurité des téléchargements, licences |
| `triage` | lecture seule : diagnostic des échecs et routage vers le bon agent |

Ordre type d'une fonctionnalité : `architecte` (interface + découpage) → agents de crate en parallèle (un crate chacun),
tests **ciblés** → relecture par `reviewer` → corrections, puis tests du crate **une fois** → vérification complète, une fois,
à la fin (rétro du 2026-12-25 : ce sont les relectures qui trouvent les défauts, pas les passes complètes répétées).
Un agent ne modifie jamais un crate hors de son périmètre : il décrit le besoin dans son résumé final.
Les agents communiquent via des résumés courts : fichiers modifiés, API publique ajoutée, points ouverts.

**À la fin de chaque lot** : donner le suivi, voir `docs/agents/suivi.md`.

## Git

- **Pas de pull request** : une branche par version ; quand `fmt`/`clippy`/`test` passent et que `qa-systems`/`reviewer`
  ont validé, la session principale fusionne elle-même dans `main` et pousse (la CI tourne sur `main`).
- **Les tags (releases) sont validés par l'utilisateur** : jamais de tag sans son accord explicite.
  Le tag se pose sur un commit de `main` dont la CI est verte. Si ce commit n'a pas de CI (documentation seule), il faut
  que celle du dernier commit de `main` qui en a une soit verte.
- **Documentation seule** (`docs/` sauf les manuels et la feuille de route, `README*.md`) : pas de CI (filtre `paths` de
  `ci.yml`) et pas de pull request ; ces changements partent avec la version suivante (accord du 2026-12-26).
- **Accord permanent (2026-11-27)** : la session principale commite librement les docs de rétro (skill
  `retro` de mattpocock : mesures écrites, `docs/skills-mattpocock.md`, `docs/reprise.md`) ; le push suit la règle des lots.
- **Numéro de version vérifié à CHAQUE fusion d'une version dans `main`** : la version du workspace
  (`Cargo.toml`, affichée dans le pied de page) doit correspondre à la version fusionnée (ex. 7.3 → `7.3.0`) ;
  sinon, faire corriger par `platform-build` avant de pousser.
- La session principale **ne modifie pas le code elle-même** : toute correction, même d'une ligne, est déléguée à
  l'agent du périmètre (modèle adapté, Opus pour le délicat).
- **Push anticipé** (accord permanent du 2026-12-25) : une fois par ticket, sur une branche `wip-*`, tests des crates touchés
  au vert, pour que la CI Windows et macOS tourne pendant la suite. La vérification complète précède toujours le push final.
- Plusieurs worktrees en parallèle : chacun garde **son propre** `CARGO_TARGET_DIR` (artefacts mélangés sinon).

## Définition de « terminé »

`fmt`, `clippy -D warnings` et `test` passent sur tout le workspace ; aucun test n'appelle un vrai service réseau
(mocks `wiremock`) hors tests `#[ignore]` explicites ; `reviewer` a validé tout `unsafe` ou code réseau nouveau.

### Tests portables (rétro n° 4, 2026-11-26)

Les tests passent aussi sous Windows et macOS, que la vérification locale ne lance pas : chemins construits composant
par composant (jamais `join("a/b")`), racines temporaires canonicalisées (`/var` → `/private/var` sous macOS),
aucun chemin absolu Unix en dur, cas propres à un OS (noms non UTF-8 refusés par APFS, liens symboliques, droits)
sous `cfg` ou sautés proprement. `qa-systems` et les agents de crate appliquent cette règle à tout test écrit.

### Essais réels et livraison (rétro n° 4)

- Le guide d'essai nomme les jeux que l'utilisateur a choisis à la conception (rétro du 2026-12-26).
- Le guide d'essai d'une version inclut toujours les jeux à cas particuliers touchés par la version (jeu
  multi-disquette tiré d'une archive, CD 32X, disquettes MANIACD, sauvegardes d'état).
- Relecture par `reviewer` **opus** pour tout code de sauvegardes, de données de l'utilisateur ou de déplacement de
  fichiers ; sonnet ailleurs.
- Défaut trouvé à l'essai réel d'une version : on tague la version essayée, puis on corrige en **x.y.1**.

**Quand `qa-systems` rend `À CORRIGER` (ou qu'une commande échoue)** : suivre la boucle d'échec, voir `docs/agents/boucle-echec.md`.

## Agent skills

### Issue tracker

Tickets dans GitHub Issues (`jerhome/emu-rust`), sans pull request. Voir `docs/agents/issue-tracker.md`.

### Triage labels

Étiquettes par défaut : `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. Voir `docs/agents/triage-labels.md`.

### Domain docs

Contexte unique : glossaire `docs/glossaire.md`, ADR `docs/adr/`. Voir `docs/agents/domain.md`.

