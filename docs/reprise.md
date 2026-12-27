# Reprise — état et prochaines tâches

À lire en début de session (surtout en changeant de machine : la mémoire de Claude est locale à chaque poste).
Mis à jour à chaque fin de session. **En début de session : `git fetch` puis lire ce fichier** (règle commune
d'agents-home, ajoutée après la divergence du 2026-11-25).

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

## État au 2026-12-26 — 8.4.0 prête, publication sous conditions (#25)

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
- **Publication** : accord de l'utilisateur le 2026-12-26 pour pousser, fusionner dans `main`, taguer `v8.4.0`, passer la ligne
  8.4 des `README` à « livrée » et fermer le #25, si la vérification complète, la CI des trois systèmes et l'essai à blanc des
  paquets sont verts. Sinon, s'arrêter et le prévenir. Elle est faite si le tag `v8.4.0` existe.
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
- **Décidé, en cours** : jobs parallèles pour Mac et Windows, gardés seulement si le gain est net ; tests lents allégés sans
  retirer un cas ; CI de `main` arrêtée en vert si le contenu est identique à une CI verte de la branche ; fichiers des tests
  en mémoire sous Linux ; préversion publiée sans attendre Docker. CI sur la branche `wip-ci`, tests sur `wip-8.4`.
- **Mesuré sur OVH** : 31 tests sur 1 930 font la moitié du temps des suites d'emu-ui, emu-library et emu-runtime ; fichiers en
  mémoire : 3 à 22 % de moins.
- **Méthode** : suivi à la fin de chaque lot, sans minuterie ; le guide d'essai nomme les jeux choisis à la conception.

## À ne pas reproposer

- Manette Super Nintendo : close. Fichiers cachés du Finder et rangement du code de la 8.1.1 : notés, pas de ticket.
- Tests Linux gardés sur OVH et en CI ; pas d'alerte de CI rouge au démarrage.

Dettes et décisions plus anciennes : `docs/reprise-8.2.md` (jusqu'à la 8.2) et `docs/reprise-1.0.md`.
