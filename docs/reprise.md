# Reprise — état et prochaines tâches

À lire en début de session (surtout en changeant de machine : la mémoire de Claude est locale à chaque poste).
Mis à jour à chaque fin de session. **En début de session : `git fetch` puis lire ce fichier** (règle commune
d'agents-home, ajoutée après la divergence du 2026-11-25).

## État au 2026-12-29 21:47 — 8.6.1, essai fait, publication en cours

- **Essai de l'utilisateur sur le Mac** (1942, `ec8a630`) : étapes 2 à 5 OK (image, sauvegarde en pleine partie, menu à la
  manette, relance). Étape 1, un ancien état, pas faite ; l'échange avec la 8.6.0 est vérifié par ailleurs.
- **Accord donné** pour `main`, `v8.6.1` et la fermeture de #42. La page des versions de GitHub dit si elle est en ligne.
- **Ensuite** (décision du 2026-12-29) : dépôt privé pour la 9.0, avant tout nouveau code.

## État au 2026-12-29 19:36 — 8.6.1 codée, branche `wip-8.6.1`

- **#43 fermé** : Docker en noVNC (clavier, redémarrage, contrôle `scripts/test-docker-novnc.sh` dans `release.yml`), CI verte
  sur les trois systèmes. Les pages de cores défilent.
- **#42 codé et relu** : images des états, « Remplacer cet état ? », menu qui défile et suit le focus aux flèches et à la
  manette. Contrat : `docs/design/v8.6.1-images-etats.md` ; ADR 0011 amendée. Il se ferme à la fusion dans `main`.
- **Vérifié** : `check.sh` complet sur le code final, 3573 tests réussis, 0 échec, `window` comprise. États échangés dans les deux
  sens avec le vrai code de la 8.6.0 (1942, Maniac Mansion C64).
- **Mesuré sur le Mac** (30 sauvegardes par jeu, 10 ms au plus par image) : 1942, 1,6 ms en médiane et 2,5 ms au pire ;
  Metal Slug 3, 4,3 et 7,2 ms. Coupures de son : pas mesurables sans fenêtre, à écouter à l'essai (étape 3 du guide).
- **Prochaine action** : l'essai de l'utilisateur sur le Mac avec 1942 (`docs/guide-essai-8.6.1.md`), puis son accord pour
  `main` et `v8.6.1`.
- **Pas essayé en vrai** : défilement avec une manette, et avec la vraie liste de FinalBurn Neo.
- **À la publication** (accord de l'utilisateur) : date dans le CHANGELOG, « Version stable » des deux README, feuille de
  route.

## État au 2026-12-29 17:01 — essai Linux et Docker de la 8.6.0 fait

- **Linux (WSL)** : installation et jeu OK.
- **Docker dans le navigateur** : KO avec l'image publiée (clavier muet, redémarrage qui échoue). OK après correction à la main
  dans le conteneur d'essai, sauvegarde F2 / F4 comprise. Ticket #43 (8.6.1) : causes et correction essayée.

## État au 2026-12-28 22:35 — 8.6.0 publiée

- **Publiée** le 2026-12-28 à 22:32 : étiquette `v8.6.0` sur `7d46c2f` = `main`, archives et empreintes contrôlées, image
  Docker `8.6.0`. Vérification complète : 3533 tests réussis, 0 échec ; CI verte. #8, #27 et #36 à #39 fermés.
- **Essais de l'utilisateur** : Mac et PC OK (Macintosh, X68000, Thomson, Apple II à trois disquettes sous Windows).
- **Pas de 8.7** : la 8.6 est la dernière 8.x. L'arcade à disque dur et les archives (`.rar`, `.lzh`, `.lha`) passent en 9.x
  (#41).
- **8.6.1 à l'étude** (#42, `question`) : images des états sauvegardés. L'utilisateur y réfléchit ; ne rien commencer sans son
  accord.
- **Oric** : un core libretro existe depuis octobre 2026 (<https://github.com/WizzardSK/oricutron-libretro>), hors du site
  officiel. Décision de l'utilisateur : rien à essayer avant qu'il y soit.
- **Correction Apple II sous Windows** : `applewin` ne coupe les chemins que sur « / » (`media/core_path.rs`,
  `media/core_copies.rs`). Vérifiée en CI avec le vrai core (étape temporaire, retirée ; voir `5127ecc`).
- **Limites notées, non corrigées** : sur un disque sans verrous, deux fenêtres sur le même jeu Apple II peuvent perdre
  une sauvegarde ; accents dans les chemins sous Windows, pas vérifiés avec `applewin`.

## État au 2026-12-28 19:52 — 8.6.0-rc.2 publiée

- **Essai de la rc.1 sur le Mac** : étapes 1 à 9 OK (L'Aigle d'or au 2e essai, avec le modèle `TO7/70`). Étape 10
  (PC Windows) pas faite. Son « un peu crad » sur SimCity 2000, sans gêne.
- **Publiée** : étiquette `v8.6.0-rc.2` sur `cac6834`, depuis `wip-8.6`, sans fusion dans `main`. CI verte (Linux,
  macOS, Windows) ; vérification complète : 3523 tests réussis, 0 échec, `window` comprise ; empreintes contrôlées.
- **Contenu** : « Installer le core » dans la fenêtre d'ajout quand le core d'une machine ajoutée a été supprimé ;
  icône macOS nette en petite taille (`scripts/make-icns.py`) ; guide complété.
- **Prochaine étape** : essai de la rc.2, guide `docs/guide-essai-8.6.md`, étapes 11 et 12 (Mac), puis 10 (PC).
  Fiche (lecture seule) : <https://claude.ai/artifact/Uym8C51eTJjwBxE7JhvZbp>.
- **Publication Mac** : GitHub peut manquer de machines macOS Intel (« not acquired by Runner », job annulé après
  15 minutes). Relancer avec `gh run rerun <id> --failed` : les autres archives sont gardées.
- **Notés, non corrigés** : ligne sans raison dans la fenêtre d'ajout si une définition modifiée à la main cite un core
  inconnu ; `make-icns.py --check` contrôle les types d'entrées, pas leur contenu.

## État au 2026-12-28 02:36 — 8.6.0-rc.1 publiée

- **Publiée** : étiquette `v8.6.0-rc.1` sur `e332bc0`, CI verte (Linux, macOS, Windows), 3516 tests réussis.
  Fiche d'essai : <https://claude.ai/artifact/Xw64sRrkhHip9fv6CT7dSk> (lecture seule).
- **#36 à #39 codés** sur `wip-8.6` ; version `8.6.0-rc.1`. L'utilisateur a autorisé la version d'essai : étiquette
  posée depuis `wip-8.6`, **sans fusion dans `main`**.
- **Prochaine étape** : l'essai de l'utilisateur (guide : `docs/guide-essai-8.6.md` ; Mac, puis PC ; Macintosh et X68000 d'abord). PC-98, MSX2, CD-i et Atari 800 : pas à essayer, à sa
  demande.
- **Essais avec les vrais cores** (`docs/essais-ordinateurs-8.6.md`) : X68000 et Macintosh sans nouveau défaut sur
  `c41b676` ; la correction Windows d'applewin (`36bb4fb`) passe les tests de la CI Windows, pas encore essayée en vrai.
- **Limites connues** : voir `CHANGELOG.md`. À la livraison : README (voir ci-dessous) et « Closes » des tickets à la
  fusion.

## État au 2026-12-27 — 8.6 commencée (#27)

- **Grill fait** avec l'utilisateur : `docs/specs/v8.6-ordinateurs-grill.md`. Branche `wip-8.6`, partie de `wip-8.5`,
  dont les points de reprise partiront dans `main` avec la 8.6.
- **Spec publiée** : ticket #27, 42 besoins, trois points d'entrée des tests validés par l'utilisateur.
- **Tickets** : #36 (fichiers protégés, disquettes regroupées), puis #37 (clavier, souris, quatre machines, label), puis #38
  (X68000) et #39 (Macintosh), indépendants l'un de l'autre.
- **#36, contrat écrit et relu deux fois** : `docs/design/v8.6-ordinateurs.md`, ADR 0025 amendée, acceptée par
  l'utilisateur le 2026-12-27. Aucun ordinateur n'a été ajouté avec la 8.5 (dit par l'utilisateur) : rien à reprendre.
- **#36, lot 0 posé** (signatures) : `check.sh` complet sur OVH, 3302 tests réussis, 0 échec. **Fait depuis** : lots 1, 2 et 4 relus,
  corrigés, commités ; lots 3 et 5 relus, corrections en cours. **Reste** : lot 6 et vérification complète. Noté, non corrigé (existait en 8.5) : ajouter un `.m3u` à côté d'un groupe de
  disquettes fait perdre son favori et son historique (`scan.rs`, `load_twins`). La branche n'est pas livrable entre les lots 1 et 5.
- **README à mettre à jour à la livraison de la 8.6** (demande de l'utilisateur du 2026-12-27 : accord donné), français et anglais :
  tableau des systèmes selon les essais réussis (`docs/essais-ordinateurs-8.6.md`), deux labels « Pré-testé manuellement » et
  « Pré-testé automatiquement », Oric à retirer de la 8.6 (pas de core trouvé pour macOS). La ligne 11.0 (ticket #40) est faite.
- **Jeux d'essai fournis** : Saboteur, Star Raiders, L'Aigle d'or (Thomson, à la place de Sapiens), Prince of Persia (Apple II),
  Final Fight, ROM X68000 et Mac II, disque System 6.0.8. SimCity 1.5 plante (« coprocessor not installed ») : autre jeu à choisir.

## État au 2026-12-27 — 8.5.0 publiée (#26, #33 à #35)

- **Code et documentation finis** sur `wip-8.5`, version `8.5.0` : machine « Arcade » (FinalBurn Neo, MAME 2003-Plus).
  Contrat : `docs/design/v8.5-arcade.md` ; ADR 0025 amendée, acceptée ; grill : `docs/specs/v8.5-arcade-grill.md`.
- **Vérification complète** du code (`0bc99fe`) : 3302 tests réussis, 0 échec, `window` comprise ; relectures faites et corrigées.
- **8.5.0-rc.1 publiée** le 2026-12-27 (tag `v8.5.0-rc.1` sur `40ad902`), avec l'accord de l'utilisateur ; paquets et empreintes
  contrôlés. #33, #34 et #35 fermés.
- **8.5.0 publiée** le 2026-12-27 (tag `v8.5.0` sur `78eaae1`), avec l'accord de l'utilisateur ; paquets et empreintes contrôlés,
  #26 fermé. Même code que la rc.1. L'accord est épuisé : tout nouveau push sur `main` ou tag en demande un nouveau.
- **Suite** : 8.6, ordinateurs (`docs/roadmap.md`), à commencer seulement à la demande de l'utilisateur.
- **Essai réel du 2026-12-27 sur le Mac** : étapes 1 à 9 OK (Metal Slug 3, Street Fighter Alpha 2, OutRun, 1942), étape 10 pas
  faite (sons à part, faute de jeu). Pas essayé : scores Neo Geo après une partie gratuite.
- **Décision de l'utilisateur (2026-12-27)** : accélérateur d'OutRun absent des manettes sans R2, non corrigé, noté dans les
  limites. À proposer un jour : l'arcade dans « Remappage des boutons » (`library/pad_settings.rs`, `SYSTEMS`).
- **Limites connues** : voir `CHANGELOG.md`. Choix de Claude, réversible : marque « autre version » gardée avec FinalBurn Neo,
  parfois en trop, avec un texte adouci.
- **Notés, non corrigés** :
  - `library/custom_systems.rs`, `start_found_dats_import` : une base trouvée pendant le téléchargement des seules listes
    d'arcade attend la mise à jour suivante ; `dat_work_pending` ne compte pas `dat_queued` ;
  - `scan/arcade.rs`, `in_lower_case` : `Outrun.zip` et `outrun.zip` côte à côte, le premier n'est pas marqué sous MAME ;
  - `spawn_plan` (rangement) a trop de paramètres ; des refus d'emu-library restent en anglais.

## État au 2026-12-26 — 8.4.0 publiée (#25)

- **8.4.0 publiée** le 2026-12-26 à 22:17 : fusion dans `main` et tag `v8.4.0` (`be05326`), paquets, empreintes et image Docker contrôlés,
  ticket #25 fermé. **Suite** : 8.5, arcade (#26), branche `wip-8.5` (partie de `b5c75a1`, à mettre à jour depuis `main` avant tout code).
- **Code fini** sur `wip-8.4`, version `8.4.0` : machines à CD ajoutées par l'utilisateur (PC Engine CD, Amiga CD32,
  Neo Geo CD…), base Redump cherchée dès l'ajout, plusieurs disques, BIOS absent signalé, export et import d'une machine.
  Contrat : `docs/design/v8.4-cd.md` ; ADR 0025 amendée, acceptée par l'utilisateur ; grill : `docs/specs/v8.4-cd-grill.md`.
- **Relectures** : opus pour les lots 2, 3, 4, 5, 8 et 9, puis revue finale (règles et ticket), corrections faites.
- **Règles posées** : l'ajout d'une machine ne supprime jamais un jeu déjà en base ; « Remplacer » à l'import garde les
  extensions, les cores (en tête) et les bases en place ; un choix fait pour un ordinateur (« Ne plus avertir ») n'est pas
  exporté.
- **8.4.0-rc.1 publiée** le 2026-12-26 (tag `v8.4.0-rc.1` sur `1548b33`), paquets et empreintes contrôlés.
- **Corrigé depuis la rc.1**, relu : recherche mot par mot (« Amiga CD32 »), BIOS Neo Geo CD reconnus par sha1, message AROS faux
  au Journal, délai de 60 s et étape affichée pour le test instable du changement de langue (cause non prouvée).
- **Essai réel du 2026-12-26 sur le Mac** : étapes 1 à 8 OK avec de vrais jeux PC Engine CD (`.zip`), CD32 (`.iso`) et Neo Geo CD
  (pistes MP3). Pas essayé, à voir plus tard : sauvegardes faites dans les jeux, `.chd`, jeu en plusieurs CD ; étape 9 (Amiga sur
  disquettes) OK. L'utilisateur valide la 8.4 (« la 8.4 me va », 21:02).
- **À surveiller, Neo Geo CD** : 354 coupures de son comptées au Journal en 90 s sur Metal Slug (aucune gêne signalée) ; `neocd` écrit
  ses sauvegardes de jeu dans `system/neocd/neocd.srm`, un seul fichier pour tous les jeux, hors de `saves/`. Les tests à vrais cores
  (`crates/emu-ui/tests/custom_disc_real.rs`, à lancer à la main) se servent de disques libres ou fabriqués.
- **Limites connues** : voir `CHANGELOG.md`.
- **Notés, non corrigés** :
  - `library/custom_systems.rs` est trop gros (près de 2 900 lignes) : sortir l'export et l'import dans
    `library/transfer.rs`, et la réunion de deux définitions à côté de `merged` ; un seul prédicat « machine à CD ajoutée » ;
  - la raison d'un essai raté reste en anglais dans la boîte française ;
  - import : définition modifiée à la main pendant les questions, sans nouvel avertissement ; avertissement inexact si le
    core préféré n'est pas dans la définition ; `.dat.new` laissé par un arrêt brutal, écrasé à la recherche suivante ;
  - Kickstart CD32 combiné (1 Mio) absent de `firmware.toml` : « empreinte inattendue » possible ;
  - mauvais BIOS Neo Geo CD : l'empreinte n'est pas affichée (`FirmwareState::WrongHash` ne porte que le md5) ;
  - relecture finale : commentaire de `FirmwareSpec.hash` à corriger (`cores/info.rs:179`) ; la ligne de commande dit « wrong hash »,
    l'interface « unexpected hash » (`cores_cli.rs:155`) ;
  - tests encore longs : `sevenz_scan.rs` (30 s), `two_processes.rs` (14 s), `prepare_mock.rs` (10 s).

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

## Rétro du 2026-12-26 (8.4.0-rc.1)

Questionnaire et mesures : <https://claude.ai/artifact/NBqf54Xs7KT7tKaFqGHhr2> (base `reponses`, ne pas y écrire).

- **Objectif de l'utilisateur** : CI de 5 à 10 minutes par système. Départ : Linux 5 min, Windows 10 min 40, Mac 21 min (13 à
  21 min à travail égal).
- **Fait, livré avec la 8.4.0** : jobs parallèles pour Mac et Windows ; tests lents allégés sans retirer un cas ; CI de `main` sans tests
  si le contenu est identique à une CI verte de la branche ; fichiers des tests en mémoire sous Linux ; préversion publiée sans
  attendre Docker (pas encore vue en vrai : la 8.4.0 est une version finale).
- **CI mesurée, avec cache** (run 52002637135, avant les tests allégés) : Windows 5 min 50 ; Mac 9 min 55 de travail, 15 min avec 5 min
  d'attente d'une machine. Linux : 9 min 30 à 11 min 15 sans cache, à remesurer avec. Première CI d'une branche sans cache : 16 min.
- **CI de `main` au contenu déjà validé** : reconnu en 8 s, mais 15 min quand même la première fois pour créer le cache (run 52006469666).
- **Tests sur OVH** : emu-library 20,9 → 12,3 s ; emu-runtime 23,3 → 11,7 à 15,8 s ; quatre tests d'emu-ui 20,7 → 1,2 s.
- **Mesuré sur OVH** : 31 tests sur 1 930 font la moitié du temps des suites d'emu-ui, emu-library et emu-runtime ; fichiers en
  mémoire : 3 à 22 % de moins.
- **Méthode** : suivi à la fin de chaque lot, sans minuterie ; le guide d'essai nomme les jeux choisis à la conception.

## À ne pas reproposer

- Manette Super Nintendo : close. Fichiers cachés du Finder et rangement du code de la 8.1.1 : notés, pas de ticket.
- Tests Linux gardés sur OVH et en CI ; pas d'alerte de CI rouge au démarrage.

Dettes et décisions plus anciennes : `docs/reprise-8.2.md` (jusqu'à la 8.2) et `docs/reprise-1.0.md`.
