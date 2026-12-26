# Reprise — état et prochaines tâches

À lire en début de session (surtout en changeant de machine : la mémoire de Claude est locale à chaque poste).
Mis à jour à chaque fin de session. **En début de session : `git fetch` puis lire ce fichier** (règle commune
d'agents-home, ajoutée après la divergence du 2026-11-25).

## État au 2026-12-26 — 8.4.0-rc.1 publiée, essai réel à faire (#25)

- **Code fini** sur `wip-8.4`, version `8.4.0-rc.1` : machines à CD ajoutées par l'utilisateur (PC Engine CD, Amiga CD32,
  Neo Geo CD…), base Redump cherchée dès l'ajout, plusieurs disques, BIOS absent signalé, export et import d'une machine.
  Contrat : `docs/design/v8.4-cd.md` ; ADR 0025 amendée, acceptée par l'utilisateur ; grill : `docs/specs/v8.4-cd-grill.md`.
- **Relectures** : opus pour les lots 2, 3, 4, 5, 8 et 9, puis revue finale (règles et ticket), corrections faites.
- **Règles posées** : l'ajout d'une machine ne supprime jamais un jeu déjà en base ; « Remplacer » à l'import garde les
  extensions, les cores (en tête) et les bases en place ; un choix fait pour un ordinateur (« Ne plus avertir ») n'est pas
  exporté.
- **Publiée** le 2026-12-26 : fusion dans `main` et tag `v8.4.0-rc.1` (`1548b33`), avec l'accord de l'utilisateur ;
  paquets et empreintes contrôlés.
- **Test instable** : `a_configuration_not_read_again_after_a_switch_is_never_written_over` a dépassé ses 20 s une fois
  en CI Linux (run 51982694388), cause non prouvée. Avant la 8.4.0 : délai de 60 s et étape affichée à l'échec.
- **Suite** : essai réel sur le Mac (`docs/guide-essai-8.4.md`, fiche en lecture seule pour Claude :
  <https://claude.ai/artifact/R2dV63Ebd5DsGr2zZVuLNp>), sans export ni import (demande de l'utilisateur) ; correctifs, puis
  8.4.0 et ligne 8.4 de la feuille de route des deux `README` (accord à demander).
- **Jamais essayé** : un vrai jeu PC Engine CD, CD32 ou Neo Geo CD. Les tests à vrais cores
  (`crates/emu-ui/tests/custom_disc_real.rs`, à lancer à la main) se servent de disques libres ou fabriqués.
- **Limites connues** : voir `CHANGELOG.md`.
- **Notés, non corrigés** :
  - `library/custom_systems.rs` est trop gros (près de 2 900 lignes) : sortir l'export et l'import dans
    `library/transfer.rs`, et la réunion de deux définitions à côté de `merged` ; un seul prédicat « machine à CD ajoutée » ;
  - la raison d'un essai raté reste en anglais dans la boîte française ;
  - import : définition modifiée à la main pendant les questions, sans nouvel avertissement ; avertissement inexact si le
    core préféré n'est pas dans la définition ; `.dat.new` laissé par un arrêt brutal, écrasé à la recherche suivante ;
  - Kickstart CD32 combiné (1 Mio) absent de `firmware.toml` : « md5 inattendu » possible.

## État au 2026-12-26 — 8.3.0 publiée (#24, #29, #30)

- **8.3.0 publiée** le 2026-12-26 (`0cfd4fc`, pull request #31 fusionnée par l'utilisateur), paquets et empreintes
  contrôlés. Essai réel de la rc.1 : dix étapes OK, 8.2 comprise. Aucun changement de l'application depuis la rc.1.
- **Tag** : le push d'un tag depuis une session Claude dans le cloud est refusé (403) ; l'utilisateur l'a poussé lui-même.
- **Suite** : 8.4, systèmes personnalisés sur CD (#25), branche `wip-8.4` (partie de la 8.3.0). Elle contient déjà ce point
  de reprise et le filtre `paths` de `ci.yml` : pas de CI pour la documentation seule. Filtre à contrôler au premier push.
- **Reste à essayer** : changer de disque en cours de jeu (présent dans le menu, pas demandé par le jeu essayé).
- **8.2.0 publiée** le 2026-12-26 (`cae490c`). **8.3** : branche `wip-8.3`, worktree `../emu-rust-wt83`.
- **#29, jaquettes** : terminé, fermé par la fusion.
- **#30, écrans** : lots 0 à 3 faits et relus : onglets des Réglages et des Cores, volet du bas repliable, menu
  « Ordinateurs », fenêtre Infos. Contrat : `docs/design/v8.3-ecrans.md` ; ADR 0016 amendée (accord de l'utilisateur).
- **Accord de l'utilisateur** le 2026-12-26, captures vues : fusion dans `main` et tag `v8.3.0-rc.1`, faits
  (`67d6590`), paquets et empreintes contrôlés.
- **Essai réel** : `docs/guide-essai-8.3.md`, 8.2 et 8.3 ensemble ; correctifs en 8.3.1.
  Fiche remplie par l'utilisateur (lecture seule pour Claude) : <https://claude.ai/artifact/Eupz7HBVuWNz41aESnMozs>.
- **Limites connues** (CHANGELOG) : colonne des systèmes et pied de page hors d'atteinte de la croix depuis la grille ;
  apprentissage de manette non enregistré perdu en quittant les Réglages ; CD `.bin`, `.img` et `.ccd` qui avertissent
  encore pour les disquettes.
- **Notés, non corrigés** :
  - `app.rs`, appel de `finish_key` (touches relâchées pendant une partie) : aucun test ne garde le branchement ;
    étapes 9 et 10 du guide ;
  - « Ouvrir le dossier » : chemin testé pour Windows, macOS et Linux, ouverture jamais essayée en vrai ;
  - écran Cores, onglet BIOS : cite le BIOS Mega CD américain par défaut, sans tenir compte des jeux présents ;
  - focus visible perdu après la fermeture d'une fenêtre à la souris (`ui/tabs.rs`).

## État au 2026-12-26 — 8.2.0 (#23), interface en français et en anglais

- **Les cinq étapes du #23 sont faites** sur `wip-8.2` : contrat (`docs/design/v8.2-langue.md`, ADR 0028), choix de la langue,
  conversion de tous les écrans, fermeture (plus de texte provisoire, `no_french_left` actif), relecture de tout l'anglais par un
  agent qui n'a pas traduit, 52 captures (26 écrans, deux langues). Pas d'essai réel avant la publication : l'utilisateur
  essaiera la 8.2 et la 8.3 ensemble, correctifs ensuite en 8.3.1.
- **Règle à retenir** : tout nouveau texte a ses deux versions ; Journal, terminal et causes venues d'ailleurs en anglais.
- **Pas vus en capture** : étapes 2 à 4 de l'assistant, bas des Réglages, fenêtres de BIOS et de confirmation.
- **À décider par l'utilisateur** : lien de `README.md` vers `README.en.md`, et sa version stable et son état de la 8.2 (il a demandé de ne
  plus toucher à ce fichier).
- **Limites connues** : à la manette, la grille de la bibliothèque ne laisse pas atteindre les Réglages ni le
  pied de page (repris par la 8.3) ; l'assistant et le menu en jeu, si. Une capture `--dump-window` sur un dossier de données
  neuf crée la base : l'installation passe ensuite pour existante, donc en français.
- **Défaut ancien, non corrigé** : page Ranger, Journal, F1, puis « Journal » : Échap tourne entre l'Aide et le Journal
  (`library/mod.rs`, `journal_back` et `help_back`).
- **Défauts d'affichage anciens, vus sur les captures, non corrigés** : « Game Boy Advance » coupé en « Game Boy … » dans la colonne
  des systèmes ; Journal en français avec « PgUp / PgDn » ; boutons mal centrés dans la bibliothèque vide ; barre de titre trop
  courte dans les options du core ; « manuel » affiché deux fois dans Cores.
- **Chemins complets encore au Journal** (ancien, noté au CHANGELOG 8.2.0) : `emu-runtime/src`, `identity.rs`, `saves.rs`,
  `media.rs`, `snapshot.rs`. Correction mécanique avec `file_name`, à faire en 8.2.1 ou 8.3.
- **Vérification complète sur OVH** : l'étape `window` est sautée sans échec si `libxkbcommon-x11.so.0` manque ; la donner par
  `LD_LIBRARY_PATH` et lire la ligne `passed:`.
- **8.3 (#24)** : jaquettes commencées sur le PC le 2026-12-25, écrans à attendre ; spec prête, code sur le PC après la fusion de la 8.2 dans `main`.

## État au 2026-12-25 — v8.1.1 publiée, essai réel fait

- **Essai réel fait sur le Mac** (fiche <https://claude.ai/artifact/Cb7QFz3Nv6a73PunT6NwEc>, bilan dans le #19) : aucun
  défaut lié au `.7z`. **Accord de l'utilisateur** le 2026-12-25 pour la fusion dans `main` et le tag `v8.1.0`.
- **Pas essayé à la main** : écriture sur une disquette puis relance, sauvegarde dans un jeu DOS, annulation du
  rangement, Windows.
- **8.1.1** (branche `wip-8.1.1`, worktree `../emu-rust-wt811`) : #20 trié le 2026-12-25, séparé puis fermé.
  - **#21 fait** (2026-12-25 14:58) : le bandeau ne demande que le fichier du modèle ou de la région du jeu. Relu
    (`code-review`, puis `reviewer` opus), `check.sh` vert sur OVH ; bandeau revu à l'écran par
    l'utilisateur le 2026-12-25 (jeu Amiga, build `fded20f`) : OK. Nouveau dans `emu-runtime` : `preview_save_name`, le nom de sauvegarde d'un jeu sans rien écrire. Limites notées :
    - disquette inscrite puis supprimée, autre disquette de même taille jamais lancée : le bandeau peut ignorer les
      options du jeu, ou lire celles de son homonyme (le lancement reste juste) ;
    - quelques accès disque sur le fil de l'interface à chaque sélection d'un jeu Amiga (partage réseau lent) ;
    - `docs/design/v7.5-finition-pc.md` §8 décrit encore l'ancienne règle du bandeau.
  - **CI rouge sur `05e6197`** (Windows seulement, un test) : corrigée par `bfd6687`, CI verte sur `d04de77`.
  - **Rétro du 2026-12-25** (questionnaire <https://claude.ai/artifact/TpWpkLHPMbB1GPMWYkQ8kk>, mesures en tête) :
    - décidé : relire avant de relancer tous les tests ; push anticipé d'une branche `wip-*` permis une fois par ticket
      (`CLAUDE.md`) ; mode par crate de `check.sh` (`-p`), avec compilation incrémentale ; plus de construction finale dans la
      CI des branches `wip-*` ; limite de charge d'`ovh-other` passée de 3 à 4 (agents-home) ;
    - gardé tel quel : tests Linux sur OVH et sur la CI (aucun temps gagné à les enlever) ; pas d'alerte de CI rouge au
      démarrage ; textes périmés laissés à la relecture finale ;
    - à suivre au prochain ticket : attente sur OVH (45 commandes sur 91 en file) et vitesse des sites hébergés ; revenir à 3
      s'ils ralentissent.
  - **#22, code terminé le 2026-12-25** : CD Mega CD, PlayStation et 3DO en `.zip` ou `.7z`, reconnus sans extraction puis
    extraits au lancement. Contrat et décisions de l'utilisateur : `docs/design/v8.1-archives-7z.md` §9.3 (§9.3.13).
    Relu lot par lot puis en entier (`code-review`, opus), sans bloquant. Guide d'essai :
    `docs/guide-essai-8.1.1.md`.
  - **Dettes du #22** (notées, aucun ticket pour le moment : choix de l'utilisateur) :
    - fichiers cachés du Finder (`__MACOSX/`, `._x`) : ignorés pour les CD seulement ; cartouches, disquettes et jeux DOS
      archivés peuvent être gênés (vu dans le code, pas essayé) ;
    - bandeau BIOS de la bibliothèque : région déduite du nom, pas celle lue sur le CD extrait ;
    - cache des CD : piste remplacée à la main par un nom de casse différente, volume HFS+ aux noms accentués, piste en
      lecture seule sous Windows (cas rares, relecture de `fc663e5`) ;
    - style : `emu-library/src/archived_disc.rs` à découper (classement du rangement), `CORE_32X` et le contrôle « autre
      console » écrits deux fois.
- « FILE NOT FOUND » sur Maniac Mansion C64 : mauvaise face insérée, pas un défaut (utilisateur, 2026-12-25).
- Maniac Mansion Amiga ne démarre pas sur le Mac, en `.7z` comme décompressé : pas un défaut du `.7z`.
- **v8.1.0 publiée** le 2026-12-25 (tag sur 88d1234, posé par l'utilisateur), CI verte ; #19 et #14 fermés.
- **Essai réel de la 8.1.1 fait sur le Mac le 2026-12-25** (build `fded20f`, Dune Mega CD en `.7z`) : extraction, jeu à la
  manette Super Nintendo, deuxième partie sans question, état rechargé après « Supprimer les CD extraits » et réextraction :
  OK. Pas essayé : CD 32X, PlayStation et 3DO archivés, Windows.
- **CI de `main` rouge le 2026-12-25** (`a6a6372`, tag non posé) : test `a_folder_deleted_between_the_two_locks_is_made_again`
  trop pressé sous Windows (250 ms), corrigé ; panne réseau de GitHub à l'envoi du fichier macOS.
  - Noté au passage, non corrigé (lu dans le code, pas reproduit) : au lancement d'un jeu à disquettes en archive, « en cours
    d'utilisation » peut s'afficher à tort si l'extraction dépasse 10 s **et** qu'une autre fenêtre touche au même jeu à cet
    instant ; relancer suffit. Piste : faire repartir l'attente après l'extraction, comme `zip_copy.rs` (`MAX_BUILDS`).
- **v8.1.1 publiée** le 2026-12-25 (tag sur `ec07a57`, accord de l'utilisateur), CI verte sur les trois systèmes, empreintes des
  paquets vérifiées ; #21 et #22 fermés. README refait ensuite (`de2da06`).
- **8.2, interface en anglais (#23)**, branche `wip-8.2`, worktree `../emu-rust-wt82` (2026-12-25 21:27) : grill fini
  (`docs/specs/v8.2-anglais-grill.md`, ADR 0028 acceptée, glossaire) ; spec écrite dans le ticket #23
  (`ready-for-agent`). Tests : écrans d'emu-ui sans fenêtre et contrôles des textes (choix de l'utilisateur).
  **Suite** : `/mattpocock-skills:to-tickets #23`.
- Ménage de la 8.1 fait le 2026-12-25 (worktrees, copies OVH, `~/7z-essai-81`) ; gardé sur OVH :
  `~/src/emu-rust-wt81-assets/tests` (cores et jeux libres pour les tests).

## État au 2026-12-24 20:50 (Mac) — #19 : 8.1.0 prête, essai réel à faire

- **Tout le #19 est fait sauf l'essai réel**, prévu le 2026-12-25 par l'utilisateur : fiche
  <https://claude.ai/artifact/Cb7QFz3Nv6a73PunT6NwEc> (base `essais`, docs e01 à e11 ; ne pas y écrire). Build essayé
  : 819071c, paquets du run `release.yml` 51654104619 (`dry_run`, gardés 14 jours), copie dans
  `~/Downloads/emu-rust-8.1.0-essai` sur le Mac. Les commits suivants ne touchent que des tests et des docs.
- **Décidé le 2026-12-24** : pas de rc, #19 et #14 ouverts jusqu'à l'essai. **Suite**, si l'essai est bon et avec
  l'accord de l'utilisateur : date du CHANGELOG à la place de « Non publié », fusion dans `main`, tag `v8.1.0`, README
  « Version stable » et feuille de route, fermer #19 et #14. Un défaut gênant se corrige avant de publier.
- **Contrôles** : `check.sh` vert sur OVH (2504 tests, fenêtre comprise) ; 31 vraies archives 7-Zip 24.08 et 26.06
  (256 Mio et BCJ2 compris) extraites à l'identique ; 147 899 archives corrompues en 15 min, aucune panique, campagne
  de nuit jugée inutile ; relecture d'ensemble opus sans bloquant ni majeur ; `code-review` fait.
- **Changé en #19** : une archive illisible (`.zip` ou `.7z`) compte comme un jeu présent et refuse « Oublier ses jeux
  et supprimer » (ADR 0025 §9 amendée, gardé par l'utilisateur) ; textes « dans une archive ».
- **Dettes ajoutées** :
  - `delete_uncertain` ouvre toutes les archives de `roms/<id>/` sur le fil de l'interface (10 s au plus par `.7z`)
    ;
  - l'avis « copies de travail séparées » (ou « Image source modifiée ») revient après une éviction (`copies.rs`, `n
    > 1`) ;
  - chemins complets au Journal hors de `scan.rs` : `added.rs`, `media.rs`, `identity.rs` (emu-runtime), `app.rs`
    (emu-ui), `clear_dos_cache` en ligne de commande (à vérifier) ;
  - `remove_orphan_copies` sans verrou : copie ajoutée au même instant par une autre fenêtre (plausible, antérieur)
    ;
  - image Docker sans `THIRD-PARTY-LICENSES.html` ; titres « en développement » périmés dans `packaging/README.txt`.
- **OVH** : `cargo-about` 0.9.3 dans `~/.local/bin` ; `~/7z-essai-81` (2,1 Go : archives dans `out`, sources et
  journaux dans `verif-19`) à garder jusqu'à la livraison. Test : `EMU_7Z_DIR=~/7z-essai-81/out
  EMU_7Z_DATA=~/7z-essai-81/verif-19/data cargo test --release -p emu-library -p emu-runtime --test real_7z --
  --ignored --nocapture`.

## État au 2026-12-24 au soir (Mac) — #18 fait sur `wip-8.1`

- **#18 fait** (plafond des copies, états et disquettes, rangement des `.7z`) : relu (`reviewer` opus, deux tours ;
  `code-review`), `check.sh` vert sur OVH, vrais cores essayés. Exception DOS décidée le 2026-12-24 et écrite dans l'ADR
  0027. **Suite** : `/clear`, puis `/mattpocock-skills:implement #19`.
- **Tranché le 2026-12-24** (ADR 0027, point 3) : CD archivé « Sûre » si la piste 1 est reconnue sans contradiction ; nom
  exact seul : « Suggérée » ; `.bin` seul inconnu dans une archive : « ambiguë ».
- **En place** : `emu-runtime` `eviction.rs` (plafond) et `work_note.rs` (note de l'état, marque `.<dossier>.reset`) ;
  `emu-library` `tidy/plan/archived_disc.rs` ; réglage « Cache d'extraction » (`archive_cache_mb`).
- **À écrire en #19** (manuel, CHANGELOG, guide d'essai) :
  - « Cache d'extraction » ; un jeu à disquettes qui a une sauvegarde d'état garde sa copie ;
  - états refusés après « Réinitialiser les disquettes… », après un déplacement du dossier des sauvegardes, ou si ce
    dossier est ouvert par un autre chemin (lien) ; question pour les états d'avant la 8.1 (Amiga, Atari ST) ;
  - cartouche Mega Drive `.bin` en `.7z` absente du DAT : « ambiguë » (« Sûre » en `.zip` grâce à son en-tête).
- **Dettes du #18** :
  - un fichier d'état illisible fait garder toutes les disquettes de son core (nommé au Journal) ;
  - instantané d'un dossier DOS et rangement ne s'excluent pas (antérieur) ;
  - refontes proposées : enum à la place de `archived_disc` / `bare_bin` dans `tidy/plan.rs` (avec la 8.1.1), variantes de
    `Failure`, `Room` construit trois fois, `Room::make` long ;
  - `atarist_hatari` (vrai core, `--ignored`) : `emutos_desktop_is_reproducible` et `nova_defense…` instables, 4 passages
    en échec sur 6 avant comme après le #18 ; à corriger dans le test.

## État au 2026-12-24 (Mac) — #17 fait sur `wip-8.1`

- **#15, #16, #17 faits.** Disquettes et jeux DOS en `.7z`, verrou par jeu, dossiers de copies créés cachés, manifeste
  v2, « Jouer quand même », refus provisoire retiré. **Suite** : `/clear`, puis
  `/mattpocock-skills:implement #18`, ensuite #19.
- **Tranché le 2026-12-24 pour le #18** (ADR 0027) : puae et hatari retiennent le chemin des disquettes dans les
  sauvegardes d'état. Donc : jamais d'éviction pour un jeu qui a un état ; dossier de travail noté dans l'état et
  chargement refusé s'il a changé ; états plus anciens : confirmation, « Non » par défaut, Amiga et Atari ST seulement.
  `PrepareOptions` devra connaître le dossier des états.
- **Session « Jouer quand même »** : ni sauvegarde d'état ni réinitialisation (elles viseraient les vraies copies).
- **Dettes du #17** :
  - deux fenêtres qui ajoutent une disquette au même jeu au même instant (antérieur, correction non simple) ;
  - ajout d'une disquette `.7z` en cours de partie et attente du verrou : sur le fil de l'interface ;
  - `.cpr` dans une archive : lancé sans le modèle 6128+ (`.zip` aussi) ;
  - core DOS qui lit `7z` puis perd son `.info` : progression cherchée sous un autre nom, masquée mais pas perdue ;
  - refontes proposées par le `code-review` : `fill`, `Added::write`, `Plan::new` / `Stage::add_source`, `Means` ;
  - `.zip` et images nues : source relue par son chemin après l'ouverture (corrigé pour le `.7z`) ;
  - `.7z` non essayé avec les vrais hatari et puae2021.
- **À écrire en #19** : un `.7z` dont la liste prend plus de 10 s est refusé ; pas d'états après « Jouer quand même ».
- **Méthode OVH** : un worktree et une copie `~/src/emu-rust-wt81-<agent>` par agent ; envoi par
  `rsync -rlpz --checksum` (avec les dates, cargo croit à jour un fichier modifié pendant une compilation), en
  protégeant `tests/roms` et `tests/cores`. Vrais cores et programmes libres : `~/src/emu-rust-wt81-assets/tests`.

## État au 2026-12-23 au soir — branche `wip-8.1`

- **#15 et #16 faits** (cartouches `.7z` reconnues, puis lancées). Worktree `../emu-rust-wt81`. **Suite** : `/clear`, puis
  `/mattpocock-skills:implement #17` (lancer Claude **dans** le worktree : les agents de `.claude/agents` y
  sont alors chargés) ; ensuite #18, #19 (spec : #14). #6 attend #19.
- **En place depuis #16** : `emu-runtime` (`prepare.rs`, `sevenz.rs`, `content_dir.rs`), portail
  `emu-ui/src/library/prepare.rs`, logique commune avec la ligne de commande `launch_prepare.rs`, listing hors du fil de
  l'interface `sevenz_names.rs`. Règles de codeurs et de mémoire **copiées** entre `emu-library` et `emu-runtime` : toute
  correction se fait dans les deux (le test d'égalité ne voit que les constantes).
- **Décision du 2026-12-23** : un `.7z` lancé après le `.zip` du même nom devient « Jeu (2) » (ADR 0027), à écrire au
  CHANGELOG et au guide d'essai en #19.
- **À voir en #18** : `archive_cache_bytes` est une constante de 2 Go (`TODO(#18)`) ; une archive sans jeu avec un
  `README.md` est cochée au rangement (`.md` = Mega Drive, `.zip` aussi).
- **Avant #19** : `cargo about generate --locked --fail`, manuel (`.7z`, « Voir les fichiers non lus »), CHANGELOG.
- **Dettes** :
  - premier fichier de jeu vide (0 octet) dans une archive : lancé alors que le scan le saute (`.zip` aussi) ;
  - fenêtre de préparation DOS : Entrée gardée enfoncée l'annule (corrigé pour le `.7z` seulement) ;
  - `list_entries` ne s'annule pas (10 s au plus, sans rien écrire) ;
  - câblage de `library/host.rs` (redémarrage, fermeture pendant une extraction) sans test ;
  - odeurs reportées de #15 : quatre lecteurs de répertoire zip à côté d'`emu_library::archive`, type pour le verrou,
    outils d'E/S mêlés à `archive.rs`, `MAX_7Z_ENTRIES` qui borne aussi le `.zip` ;
  - trois avertissements de `scan.rs` gardent un chemin complet au Journal (piste illisible, jaquette, marqueur de scan).
- **OVH** : 7-Zip dans `~/.local/bin/7z` ; vraies archives dans `~/7z-essai-81/out` (test ignoré, `EMU_7Z_DIR`), à garder
  jusqu'à la livraison. Tests avec fenêtre (`--ignored` : `launch_7z`, `launch_witness`, `shutdown`) : `check.sh` les
  lance (étape `window`) dès que `libxkbcommon-x11` est là, et annonce le saut sinon. Elle n'est pas installée sur le
  système ; repli : `LD_LIBRARY_PATH=$HOME/cap/lib/usr/lib/x86_64-linux-gnu bash scripts/check.sh window`.

## État au 2026-12-21 22:12 (Mac)

- **v8.0.2 publiée** (stable, tag sur 9f6a277 ; archives Windows, Linux, macOS Intel + `SHA256SUMS.txt`) :
  <https://github.com/jerhome/emu-rust/releases/tag/v8.0.2>. #7, #11, #12 fermés. Sans essai réel (D10).
- **Prochaine étape : 8.1**, voir le ticket #14 (`needs-triage`) : recaler `wip-8.1` sur `main`, `architecte` vérifie
  spec / ADR 0027 / design contre la 8.0.1 et la 8.0.2, puis to-spec et to-tickets ; R6 à trancher au tri.

## État au 2026-12-21 21:30 (Mac)

- **8.0.2 prête à fusionner** (branche `wip-8.0.2`, worktree `../emu-rust-wt802` sur le Mac) : `code-review`
  (Standards + Spec) faite depuis `main`, corrections commitées : 79d0166 (ui : noms du core réservés aux systèmes
  **personnalisés**, décision de l'utilisateur du 2026-12-21 ; Journal via `display_message`, borné ; nom vide après
  nettoyage = pas de nom ; tests de rendu egui : textes, ordre, intertitre, gris), fbc0e53 (version 8.0.2, CHANGELOG,
  ADR 0025 complété, provenance karri), puis lignes Markdown ≤ 120 et cette reprise.
- **Reste, dans l'ordre** : `qa-systems` (vérification complète sur OVH) ; CI de `wip-8.0.2` ; fusion dans `main` avec
  l'accord de l'utilisateur (ferme #11 et #12, puis fermer #7) ; README « Version stable » et feuille de route à la
  livraison ; tag après accord.
- **Pour une 8.0.x** : un nom du core très long contenant un chemin est coupé à 64 caractères avant le masquage des
  dossiers (bout de chemin possible) ; un chemin quelconque envoyé par le core reste affiché (comme les autres
  messages) ; `pub` → `pub(crate)` pour `KEYS_UNUSED_BY_CORE` / `core_button_names_line` ; odeurs notées : Feature Envy
  de `input_descriptors`, type pour (bouton, nom), aides dupliquées de `tests/handy_real.rs`.
- **Plugin** : `mattpocock-skills` doit être installé sur chaque poste (`/plugin install mattpocock-skills@mattpocock`),
  la marketplace seule ne suffit pas. agents-home cloné sur le Mac (`../agents-home`). `ovh-other` absent du Mac :
  vérifications par `ssh ovh-build` ; `~/src/emu-rust-wt802-ui` n'y est pas un dépôt git (recréé par `git archive`).
- **Piège `.gitignore`** : dossiers `credentials*/` et `id_*/` ignorés en silence (`git check-ignore -v <chemin>`).

## État au 2026-12-20 21:15 (PC du bureau)

- **8.0.2 démarrée** en flux Matt : grill-with-docs (page <https://claude.ai/artifact/EKFGzp6JJdoP24sMVVKvME>,
  db `reponses` : D1–D9 acceptées, D10 = **pas d'essai réel**, D11 = 3 issues de feuille de route) → spec **#7** →
  tickets **#11** (ui, 05521d3) et **#12** (qa-systems, 4705514), commités « Closes #n » dans `wip-8.0.2` ;
  amendement ADR 0025 + terme du glossaire (6544ec7). Issues de feuille de route : #8 (8.1–8.6), #9 (9.x), #10 (10).
- **Diagnostic confirmé par #12** : le vrai handy envoie ses noms **sans** suffixe « (L) » : « L — Option 1 ».
  Le défaut était l'affichage. Test `#[ignore]` `handy_real.rs`, ROM homebrew TreeJumper (GPL-3.0, épinglée).
- Cron de suivi : toutes les 15 min (choix de l'utilisateur).

## État au 2026-12-20 19:56 (PC du bureau)

- **8.0.1 stable** : version 8.0.1 fusionnée dans `main` (d0850cc, poussée) **sans essai réel** (décision de l'utilisateur) ; inclut 470e3a1 (test instable `emulator_mock`). Tag `v8.0.1` après CI verte (agent platform-build).
- **Rétro n° 5** faite (page de décisions <https://claude.ai/artifact/D7t8eHhyPvcA1pvnrC8kCA>, db `reponses`, ne pas y écrire) :
  copies locales des skills mattpocock **supprimées**, skills d'origine (`/mattpocock-skills:<nom>`) ; R1 `scripts/check.sh` +
  fiche ovh-other (`OVH_LOCAL_READY` : jeju seulement si libudev) ; R2 CI aussi sur `wip-*` ; R3 `CLAUDE.local.md` réduits
  (archives à côté) ; R5 tdd laissé au skill de Matt ; R7 setup fait (`docs/agents/`, issues GitHub, étiquettes) ; R8 CLAUDE.md
  allégé (`docs/agents/suivi.md`, `boucle-echec.md`). **À faire** : R4 = https://github.com/jerhome/emu-rust/issues/6 ; R6 = l'utilisateur lance
  `/mattpocock-skills:improve-codebase-architecture` (chemins absolus dans les messages) avant la 8.1. `paths-ignore` docs de ci.yml toujours pas fait.
- **Prochaine session** : 8.0.2 (noms des boutons du core, handy) en flux Matt : grill-with-docs → to-spec → to-tickets (issues) → implement par ticket ; puis 8.1 : to-tickets depuis `docs/specs/v8.1-7z-spec.md`.

## État au 2026-12-02 21:11 (PC du bureau)

- **v8.0.1-rc.1 taguée et publiée** (pré-release, tag sur la fusion 8fde131 dans `main` ; CI verte sur les trois OS ;
  emu-rust.exe SHA-256 76EE5E6AA1123B20D153BE9F5F7EFC91EBB6A9FD918480F24C3D6264FE57223D). Relecture opus OK
  (6 mineurs : 4 corrigés dans 96d28db, version 927261a) ; captures Xvfb faites sur OVH (filtre, messages ; Lynx `.zip`
  impossible sans core `handy` ni ROM Lynx libre dans les données de test). Le dialogue « BIOS manquant » garde le
  chemin du dossier `system/` (voulu depuis la 2.1).
- **Essai réel 8.0.1-rc.1** à faire par l'utilisateur : fiche <https://claude.ai/artifact/FVdx2SiqzQHpczFC2LjM75>
  (db, collection `essais`, docs e01 à e04 ; ne pas y écrire pendant l'essai). Ensuite : 8.0.1 stable.
- **Test instable nommé et corrigé** : `emu-runtime/tests/emulator_mock.rs` comptait les dossiers du `/tmp` commun
  (8 échecs sur 18 en parallèle ; 0 sur 30 après) → `TMPDIR` privé par test, `EnvGuard` restaure la valeur
  d'avant (470e3a1 sur `wip-8.0.1`, relu, **pas encore dans `main`** : à fusionner avec la 8.0.1 stable ou 8.0.2).
- Dettes 8.0.x ajoutées : un `.zip` est toujours extrait sur disque (dossier temporaire plein ou interdit sous
  Windows → échec, repli possible sauf pour `handy`) ; pas de `--screen` pour le filtre après clic, le dialogue
  « BIOS manquant » ni l'échec de chargement (captures faites par injection de clics, `xshot.py` du scratchpad).
- Méthode du PC : agents qui éditent sur le poste et compilent sur OVH par un script `ovh-cargo.sh` (envoi des
  fichiers suivis par `tar` sur ssh, pas de `rsync` dans le conteneur ; les suppressions ne sont pas propagées).

## État au 2026-12-01 21:05 (Mac)

- **v8.0.0 publiée** (stable, tag sur 7910308 ; archives Windows, Linux, macOS Intel + `SHA256SUMS.txt`). Essai PE1
  de la rc.1 fait : 9 étapes OK ; cas fabriqués à la main retirés (règle d'agents-home « Essais réels, contenu »).
- **8.0.1 en cours** : branche `wip-8.0.1` (**48a7068**, poussée) ; worktrees `../emu-rust-wt801` (Mac) et
  `~/src/emu-rust-wt801` (OVH). Contenu : (1) plantage Lynx `handy` depuis un `.zip` ; (3) chemins complets retirés
  des messages ; (4) filtre de plate-forme dès le clic. (2) noms de boutons du core → **8.0.2**.
  **Vague de corrections des relectures faite** (2026-12-01, Mac + OVH) : balayage du dossier temporaire en
  paramètre (`emu_runtime::sweep_stale_in`, test en tempdir), `display_message` masque aussi racines de ROMs et
  dossier temporaire (`HiddenFolders`), messages en jeu filtrés, `message_for_user` supprimé, filtre testé par id,
  `refilter` unique, erreurs BIOS relatives à `system/`, `MAX_EXTENSION_BYTES`, `handy_shape_mock.rs` nettoyé
  (`tests/support/zip.rs`, `env_guard.rs`), CHANGELOG 8.0.1, version 8.0.1.
  Vérification sur OVH à 48a7068 : fmt, clippy Linux et Windows, **2087 tests verts**.
  **Prochaine action** : relecture courte (`reviewer`, opus : chemins / données de l'utilisateur), capture Xvfb par
  `qa-systems` (non faite), CI, tag `v8.0.1-rc.1` (accord de l'utilisateur), fiche d'essai (3 points).
  Reste : rétro n° 5 (règle « pas de chemin absolu » à deux endroits, 13 enveloppes `*_inner` : une seule frontière).
  Méthode qui a marché : agents qui éditent sur le Mac et compilent sur OVH via un script `ovh-cargo.sh` (rsync
  des sources vers `~/src/emu-rust-wt801` puis cargo ; `cargo fmt` y formate sans renvoyer : rustfmt en local).
- **8.1** : `wip-8.1` recalée sur `main` (9adf632, poussée) ; **en attente** (décision de l'utilisateur), rien à faire.
- **8.3 = « Confort au quotidien »** (manette Super Famicom, jaquettes libretro, avertissement disquettes pour un CD,
  ligne « Infos », finitions) ; jgenesis sans version (« À envisager » de la feuille de route).
- **Machine de build OVH** (`ovh.jerhome.fr`, utilisateur `claude-build`, clé du conteneur
  `~/.ssh/id_ed25519_ovh_build`) : Rust 1.100, mingw-w64, Xvfb ; `. ~/.local/sysroot/env.sh` ; clone
  `~/src/emu-rust` ; clippy Linux + Windows verts (8.0.0). Builds et stockage des gros dossiers de build ; macOS
  reste sur la CI GitHub. **Ne jamais toucher `/home/jerome` ni `/home/ubuntu`.** Commandes longues détachées
  (`setsid nohup … > ~/logs/…`). Clés : conteneur du PC bureau et Mac (`ssh ovh-build`, clé `~/.ssh/id_ed25519_ovh_build`, 2026-12-01) ;
  la recréer sur tout autre poste.
- Dettes 8.0.x restantes : mineurs PU3 / PU4, écarts PQ2, tests non écrits ; racines de bibliothèque
  supplémentaires non vérifiées avant « Oublier ses jeux ».

## État au 2026-11-27 21:20 (PC du bureau)

- **8.0** (`wip-8.0`, worktree `../emu-rust-wt80`) : 21 lots sur 25. Commits du soir, chacun relu par `reviewer`
  (opus pour les données) et contrôlé par l'architecte contre le contrat : 93ffd82 (PB2 corrigé), 21bfaba (PB3 bascule,
  journal v2, PV4), a331dbd (PC1 table de 184 ids, PU1 enfant d'essai et témoin, PV2), 4efb855 (PU2 lancement d'un
  système personnalisé), de69b77 (PB4 `database` privé), puis PU3 (ajout, Réglages, textes ; commit en fin de session).
  Décisions tranchées et écrites au design §0.9 à §0.13 et dans l'ADR 0025 (lignes d'un id en conflit gelées, jamais
  purgées automatiquement ; retrait d'un id officiel = en conflit ; « Oublier » ciblé ; dossier des définitions passé
  par `TidyOptions::with_systems_dir`).
  **Reste** : PU4 (bascule en trois cas, `with_systems_dir` dans emu-ui, noms de boutons du core, entrées `--screen`
  des vues PU3/PU4), PQ2 (intégration, captures, scan et DAT sur buildbot simulé), PV1, PP2, PE1 (essai réel : copier
  le dossier de données avant, migration v8 ; guide `docs/guide-essai-8.0.md` commencé). Racines de bibliothèque
  supplémentaires non lues par `custom_games_on_disk` (à trancher en PU4 ou PQ2). Mineurs de la relecture PU3
  (tour 2) pour PU4 : « Supprimer » actif pendant une recherche de base (l'enregistrement d'office recrée le système) ;
  aucun « Oublier » pour un retrait d'id officiel alors que le manuel le cite (piste : portée `Frozen`) ;
  `can_forget_retired` lit une vue peut-être périmée (relire le disque avant un oubli `All`).
  Mineurs de la relecture PU4 (tour 2), pour une 8.0.x : chemins absolus encore possibles dans des messages
  d'erreur (`retire_custom` sous `systems/`, extrait toml de `config.toml`, `no_roms_folder` déjà en 7.6,
  `custom_systems.rs` e.to_string()) ; tests non écrits : bascule incomplète de bout en bout, « Non » du cas incertain.
  Écarts PQ2 pour une 8.0.x : capture `custom-settings` qui n'atteint pas la section (défilement animé) ; pas de
  `--screen` pour l'avertissement de contenu, le rapport de bascule incomplète, le refus « prévu en 9.0 », le message
  au redémarrage ; harnais sans `start_dat_download` ni jaquettes activables (« zéro requête » couvert par le filtre).
- **8.1** (`wip-8.1`) : **ADR 0027 acceptée** (f310967, trois tours de relecture) ; faits sur `sevenz-rust2`
  (`docs/design/v8.1-t1-verifications.md`, b4b6680) : limites mémoire des décodeurs et de l'en-tête à porter au design
  au lot T1. **`/emu-rust:implement` lançable par l'utilisateur** dès que la 8.0 est sur `main` et `wip-8.1` recalée
  (alerte mobile prévue). À demander pour T5 : archives `.7z` faites par 7-Zip sous Windows, dont une « ultra ».
- Notes pour la rétro n° 5 : le « rouge d'abord » (tdd) a été sauté deux fois par les agents (PB3, PU2), puis vérifié
  par mutation ; test instable vu une fois sur quatre passages, toujours sans nom.

## État au 2026-11-27 17:54 (PC du bureau)

- **8.0** (`wip-8.0`, worktree `../emu-rust-wt80`) : vague 2 livrée et relue — PB0 (marque de scan en base, schéma
  v8, fusion des jumelles décidée par l'utilisateur), PA1, PQ1, PF1, PR1, PP1, PD1 + PV3 (ADR 0023 amendée), PB1
  (catalogue dynamique). Commits 567af6a, fa39c77 (poussés), a0bc806 (PB1, local) et **WIP PB2 non relu** (local).
  Prochain : relecture de PB2 (reviewer opus) + code-review + qa-systems, puis PB3 (bascule, journal v2), PU1…
- **8.1** (`wip-8.1`, worktree `../emu-rust-wt81`, partie de `main`) : première version en flux mattpocock —
  grill (`docs/specs/v8.1-7z-grill.md`), spec (`docs/specs/v8.1-7z-spec.md`), ADR 0027 et design
  (`docs/design/v8.1-archives-7z.md`) recalés ; CD archivés en 8.1.1. À faire : relecture de l'ADR 0027, puis
  implement **après la livraison de la 8.0** (recaler `wip-8.1` sur `main`).
- Skills mattpocock locaux dans `.claude/skills/` (commit 7cd489b sur `main`, local), chargés par `cc` sous le nom
  `emu-rust:<skill>` ; seul code-review est lancé par Claude, les autres par l'utilisateur.
- Push de `wip-8.0` refusé par le contrôle des permissions (l'utilisateur l'a lancé avec `!`) : règle de permission
  à écrire en rétro.

## État au 2026-11-26, 21 h 20 (PC du bureau)

- **8.0 démarrée** : branche `wip-8.0` (poussée, ea52451) dans le worktree `../emu-rust-wt80` : lot **PX0 fait**
  (contrat : types et signatures, corps `todo!("lot …")`, design §0.7) + commit court dans la version (rétro n° 4,
  pied de page et `--version` : `7.6.0+<commit>`). Prochain : vague 2 — PB0 (marque de scan en base, schéma v8,
  library-assets), PA1 (`.info` étendus, library-assets 2e instance), PQ1 puis PF1 (libretro-ffi).
- **Version 10 = mobile**, méthode mattpocock ; grill tour 1 fait : `docs/specs/v10-mobile-grill.md`.

- **7.6.0 taguée** (v7.6.0 → 8476e54) après l'essai Windows de l'utilisateur (6/6 puis re-test Maniac Mansion OK ;
  fiche <https://claude.ai/artifact/W6aEFUVhcKgz4D5h1nNSA5>). Défaut trouvé à l'essai et corrigé : sauvegarde d'un jeu
  multi-disquette d'une même archive (`plan_moves`, emu-runtime), chemins complets dans le rapport sous Windows.
- `main` après le tag : dettes de jaquettes fusionnées (`clear_cover` / `clear_all_covers` / `CoverCache::remove`,
  réponses périmées ignorées), CHANGELOG « Non publié ».
- **Numérotation** : 8.0 systèmes personnalisés (Atari Lynx en premier, marque de scan en base PB0 → schéma v8 : une 7.x
  refusera la base), 8.1 7z, 8.2 anglais, 8.3 jgenesis, 8.4 CD, 8.5 ordinateurs, 8.6 arcade, 9.0 rendu matériel après
  la 8.6. 7z : conception reprise sur `wip-8.1` (partie de `main` en avance, le 2026-11-27) ; `wip-7.7` n'est plus
  qu'une archive.

## Prochaine session — dans cet ordre

0. **Intégration progressive des skills mattpocock** — plan version par version : `docs/skills-mattpocock.md` (validé le
   2026-11-26, chaque rétro valide skill par skill) :
   - adapter maintenant en copies locales dans `.claude/skills/` d'emu-rust les 6 skills du flux (grill-with-docs,
     to-spec, to-tickets, implement, code-review, retro) : français, sans PR, délégation aux agents de crate, push par
     lots ; efficacité jugée à la rétro ;
   - **tdd** sur PB0 et **code-review** (en plus de `reviewer`) sur PB0 et PA1 ;
   - tickets : des fichiers `.md` pour l'instant ; issues GitHub à partir de la 9 ou de la 10 (à évoquer en rétro) ;
   - **retro** : fusionnée avec notre rétro (questionnaire, mesures), seulement dans ce repo.

1. `git fetch`, lire ce fichier, créer le cron de suivi.
2. 8.0 : PU4 (bascule, `ui`, design §0.10 à §0.13 « Aval pour PU4 »), puis PQ2, PV1, PP2 ; essai réel PE1 après copie du
   dossier de données (migration v8). Grill v10 tour 2 si l'utilisateur le demande.
3. Après la livraison de la 8.0 : recaler `wip-8.1` sur `main`, prévenir l'utilisateur (`/emu-rust:implement`).
4. Dettes notées à l'essai 7.6 :
   - manette « Super Famicom Controller » (Windows, GUID 030000001f08000001e4000000000000) : gauche / droite inopérants
     avec le mappage par défaut ; non bloquant (nouveau mappage à la souris, précision de l'utilisateur le 2026-12-01) → 8.3 ;
   - filtre de plate-forme (colonne de gauche) appliqué seulement au clic sur « Tri : » ;
   - jaquettes libretro : nom complet demandé (« Dune (USA) (En,Fr,De,Es,It) ») alors que « Dune (USA) » existe → nom
     de secours ; la règle « 8 × 404 = source en panne » se trompe sur de vrais absents → panne seulement sur erreur
     réseau / 5xx ;
   - avertissement « l'état sauvegardé ne contient pas les disquettes » affiché aussi pour un CD (Night Trap) ;
   - message d'échec du marqueur de scan qui écrit `<base>.scanning` au lieu du vrai chemin ; `relocate` supprime une
     ligne fantôme sans le signaler ; dossiers `target/tmp/mktidy-*` laissés par les tests ;
   - test instable non identifié (≈ 1 passage local sur 3 le 2026-11-26) ;
   - mineurs de relecture : test de casse Linux dans `identity/tests.rs`, commentaire `identity.rs` (chemin absolu
     encore dans `skipped.0`) ; casse sous macOS à trancher (architecte).
5. Dettes plus anciennes : réponse `Loaded` (fait), avertissement cargo `main.rs` dans deux binaires d'emu-app ; page
   Réglages (défilement), barre d'outils sur deux lignes à 1280 px, focus initial de la bibliothèque ; idée : ligne
   « Infos » au clic droit.
6. Rétro n° 4 (2026-11-26), lots décidés : (a) commit court dans le pied de page et `--version` (`7.6.0+8476e54`,
   platform-build + ui) ; (b) étude : lancer les tests Windows en local avant de pousser (cible windows-gnu + wine) ;
   (c) qa-systems : nommer puis corriger le test instable (priorité basse). Règles écrites dans CLAUDE.md (tests
   portables, guide d'essai avec cas particuliers, reviewer opus pour les données, défaut d'essai → x.y.1).
7. Demander les caractéristiques du PC et les inscrire dans CLAUDE.md (« Cibles »).
8. Branches distantes supprimables avec l'accord de l'utilisateur : `feat/7.2-manette`, `feat/7.4-sega-cd-32x`,
   `feat/7.5-7z`.

## Budget

Arrêt fixé par l'utilisateur à 20 % d'usage hebdomadaire le 2026-11-26 (17 % à 17 h 36). Demander `/usage` aux
points de suivi.
