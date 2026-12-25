# 0027 — Archives `.7z`

Statut : **acceptée** le 2026-11-27 après trois tours de relecture, **amendée le 2026-12-22** (grill tour 2 :
préparation avant l'émulateur, DOS converti, 256 Mio, bzip2 ; puis relecture `reviewer` opus, validée sous
conditions reportées ici). Version **8.1**, branche `wip-8.1`, recalée sur `main`
(8.0.2) le 2026-12-22. Détail : `docs/design/v8.1-archives-7z.md`. Décisions de l'utilisateur :
`docs/specs/v8.1-7z-grill.md`, qui prime en cas d'écart. La spec `docs/specs/v8.1-7z-spec.md` date d'avant le tour 2 :
elle est refaite dans le ticket parent GitHub.

Historique : ex-ADR 0023 de la branche `feat/7.5-7z`, renumérotée 0027 le 2026-11-25 à la fusion Mac + PC
(décision D11) ; prévue en 7.5, puis 7.7 (D1), **renumérotée 8.1 le 2026-11-26** (part après la 8.0) ; **recalée le
2026-11-27** sur la 8.0 (catalogue dynamique, schéma v8, ADR 0023 amendée le 2026-11-27) et sur le grill tour 1
(CD archivés en 8.1.1, minimum du cache 1000, dépendance relevée par `reviewer`) ; **amendée le 2026-11-27 après
relecture** (`reviewer` : 8 majeurs ; décisions de l'utilisateur sur le DOS et l'éviction, choix techniques de la
session principale ; détail au design §0.1) ; **amendée le 2026-12-25** (#22) : textes accordés au contrat de la 8.1.1
(design §9.3), aucune décision changée.

## Contexte

Les `.zip` sont identifiés au scan et extraits au lancement (cartouches : dossier temporaire privé, toujours, depuis
la 8.0.1 ; disquettes : copie de travail persistante) ; les `.7z` ne le sont pas (ADR 0017 et 0019 : transmis tels
quels, écritures perdues). Demande de l'utilisateur du 2026-11-24. La 8.0 a préparé le terrain : `ARCHIVE_EXTENSIONS`
(`emu-library/src/custom.rs`) contient déjà `7z`, jamais une extension de définition de système personnalisé ; tant
que la 8.1 n'est pas livrée un `.7z` n'est pas identifié.

## Décision

- **Périmètre 8.1** (grill T1-4) : **cartouches et disquettes en `.7z`**, traitées exactement comme en `.zip`.
  Un **CD archivé** (`.cue` et pistes, `.iso`, dans un `.zip` ou un `.7z`) reste **refusé** au scan et au
  lancement (`ZIPPED_DISC` au scan, `LaunchRefusal::ArchivedDisc` au lancement, élargi au `.7z`) ; il est en
  revanche **rangé** (voir « Recalage sur la 8.0 », point 3). Son extraction proposée au lancement est la
  **8.1.1** (voir « 8.1.1 » ci-dessous). **Volumes** `.7z.001`, `.7z.002`… : non pris en charge, ignorés au scan
  (leur extension n'est pas `7z`).
- **Dépendance** : `sevenz-rust2 = "=0.29.0"`, `default-features = false`, `features = ["ppmd", "deflate", "bzip2"]`
  (Apache-2.0, MSRV 1.93, pur Rust, sans code C). La 0.27.0 retenue en novembre est visée par deux avis de sécurité
  corrigés en 0.28.0 (GHSA-gfwj-6cjc-4xrc, GHSA-v6j8-q85q-v55h) ; la 0.29.0 rend public le graphe des codeurs, dont
  dépend un contrôle ci-dessous.
  - bzip2 (T2-9) : **go de `reviewer` sous conditions** : `libbz2-rs-sys` ≥ 0.2.8 au `Cargo.lock`, `"bzip2-1.0.6"` dans
    `about.toml`, `bzip2-sys` absent des trois cibles, bzip2 dans le corpus de fuzz.
  - Méthodes absentes (zstd, lz4, brotli…) : archive non reconnue au scan, raison au rapport de scan ;
    `UnsupportedMethod` au lancement.
  - Chiffrement exclu (pas de feature `aes256`) : une archive chiffrée est **refusée** avec un message clair, jamais de
    mot de passe.
  - La feature de compression n'est qu'en dépendance de développement (archives de test générées). Version épinglée ;
    montée de version seulement par un lot dédié (mesures et fuzz minimal refaits).
- **Mémoire et bornes d'entrée** (valeurs T2-8 ; détail au design §2.1) :
  - fichier d'archive ≤ **1 Gio** (comme le `.zip`), contrôlé sur le descripteur ouvert ;
  - nombre d'entrées ≤ **4 096** comme le `.zip`, 65 535 pour la conversion DOS ;
  - listing par `Archive::read_with_memory_limit`, qui borne depuis la 0.28.0 l'en-tête et les structures lues :
    **24 576 Kio**, calibrés le 2026-12-22 (4 096 entrées à noms longs acceptées) ; le listing s'arrête sur annulation ou après
    **10 s**, car cette limite ne borne pas le temps (150 s mesurées sur un en-tête piégé) ;
  - décodage par `BlockDecoder::new_with_memory_limit`, un fil. emu-rust contrôle **avant** tout décodage la **somme**
    des dictionnaires et modèles du dossier : **256 Mio** plus 8 Mio de marge (tampons LZMA2, petits flux de BCJ2) ;
    quatre codeurs au plus, méthodes de la liste blanche seulement, et **jamais un compresseur alimenté par un autre
    codeur**, même à travers un filtre ;
  - la somme compte aussi les tables de probabilités LZMA (jusqu'à 6 Mio par codeur) ;
  - une panique de la dépendance est rattrapée, archive par archive, **sauf dans bzip2** : `libbz2-rs-sys` passe par
    des fonctions `extern "C"`, où une panique arrête le processus. Aucune n'est connue comme atteignable. **Risque
    accepté par l'utilisateur le 2026-12-22**, couvert par le fuzz de bzip2 (données et en-tête encodé) dans un
    processus séparé ; décision à revoir si ce fuzz, refait à chaque montée de version, trouve un arrêt ;
  - **une seule archive décodée à la fois** dans l'application, scan et lancement confondus.
- **`unsafe` de `lzma-rust2`** (assembleur du décodeur, non désactivable) : **fuzz minimal** du listing et de la
  décompression (corpus d'archives corrompues générées en test ordinaire, aucune panique ; courte campagne par
  `qa-systems` si l'outil est disponible), relecture de la dépendance par `reviewer`.
- **Scan** (`emu-library`) : identification par CRC32 + taille lus dans l'en-tête, sans décompression. Un jeu sans
  SHA1 est **pleinement reconnu** (nom, jaquette, rangement « Sûre »), aussi après l'import d'un DAT (T2-2).
  Décompression bornée d'une entrée seulement si nécessaire (NES / SNES à en-tête, sonde `.bin`, CRC absent, DAT sans
  CRC) ; bloc solide ≤ 512 Mio
  décodés (même constante que la borne CRC Mega CD). Le scan ne remplit jamais le cache. Un lecteur d'archive
  commun zip / `.7z` remplace l'analyse propre au zip, sans dupliquer ses règles. Une entrée de jeu
  chiffrée, de méthode non prise en charge ou trop gourmande en mémoire (champ `access` du listing), ou un en-tête
  chiffré ⇒ archive non identifiée, raison au rapport de scan. Liens (Unix
  `S_IFLNK` dans les 16 bits hauts des attributs, point de réparation Windows `0x400`), dossiers et anti-items
  ignorés.
- **Règle générale** (T2-3) : toute règle du `.zip` vaut pour le `.7z`, avec un test par règle, sauf exceptions écrites
  ici : DOS, `block_extract`, nettoyage du cache.
- **Préparation avant l'émulateur** (T2-1) : un `.7z` est extrait **avant** `App::build`, dans un thread de travail,
  avec une fenêtre de progression et « Annuler » (modèle : la préparation d'un dossier DOS). Seul repli sur
  le fil de l'interface : le chargement direct (design §3.1). L'API de préparation (`emu-runtime`) ne dépend pas du format ; le chemin du `.zip` reste inchangé en 8.1.
- **Lancement** (`emu-runtime`) : cartouche **toujours écrite** dans le dossier temporaire privé (T2-6), disquettes en
  copie de travail ; solide décodé en une passe pour toutes les entrées voulues ;
  **bornes absolues seulement** (aucun ratio de compression) : taille déclarée par entrée, total
  `MAX_COPY_BYTES`, arrêt dès que les octets décodés d'une entrée dépassent sa taille déclarée, taille du fichier
  d'archive bornée avant ouverture ; CRC revérifié ; écriture par l'écriture atomique existante
  (`write_atomic_with`, temporaire `.<nom>.tmp-<pid>` renommé à la fin, supprimé en cas d'erreur ou
  d'annulation) ; progression et annulation coopérative. **Pas de vérification préalable de la place libre** :
  un disque plein pendant l'écriture donne une erreur claire (`DiskFull`), temporaire nettoyé, cartouche comprise.
- **Sauvegardes, `.zip` puis `.7z`** (décision de l'utilisateur du 2026-12-23, #16) : la règle d'homonymie de la 2.1
  (ADR 0011) est inchangée. `Jeu.7z` lancé après `Jeu.zip` avec le même core est un autre fichier : il reçoit
  « Jeu (2) » et démarre sans les sauvegardes du `.zip`, qui restent intactes.
- **Transmis tel quel** : un `.7z` n'est passé tel quel au core que si celui-ci liste `7z` dans
  `valid_extensions` ; `block_extract` ne vaut **pas** pour le `.7z` (il ne vaut que pour le zip, règle
  inchangée). Sinon : extrait comme une cartouche ou des disquettes en zip. Disquettes : un `.7z` qui contient des
  images acceptées est toujours extrait (ordre du design 3.0 §3.5.1, ADR 0017 / 0019).
- **Cartouches d'ordinateur** (décision de l'utilisateur du 2026-12-24, #17) : une cartouche d'ordinateur en `.7z`
  (C64 `.crt`, CPC `.cpr`, MSX) suit la règle des cartouches de console : extraite dans le dossier temporaire privé,
  supprimé à la fin de la partie. Seule différence : elle l'est même si le core liste `7z` (le binaire de VICE le liste,
  pas son `.info`).
- **DOS** (T2-5, **remplace** la décision du 2026-11-27 « tel quel ou refusé ») : si le core installé liste `7z`, il
  reçoit l'archive telle quelle, **sauf** si le jeu a déjà une progression `<save_name>.pure.zip` : il reste alors
  converti (T2-10) ; sinon emu-rust **convertit l'archive entière** en `.zip` stocké dans le cache DOS au
  premier lancement, sur le modèle de l'instantané d'un dossier (ADR 0018 §2.1). Jamais d'extraction partielle.
  - Emplacement `<data>/cache/<core>/from-7z/<save_name>.zip` : le sous-dossier et un manifeste propre séparent ces
    copies des instantanés de dossiers, qui ne sont **jamais** nettoyés.
  - Copie valable tant que la taille et la date de l'archive source n'ont pas changé, ou à défaut sa taille et son
    CRC32, et tant que le `.zip` a la taille notée ; sinon reconstruite, après suppression du manifeste puis de l'ancien
    `.zip`. La progression, dans le `.pure.zip`, n'est jamais touchée.
  - Comptée dans `archive_cache_mb` et évinçable ; plus grosse que le plafond entier : refus « augmentez le cache
    dans les Réglages ». Au scan et au rangement, règle du zip DOS inchangée.
- **Cache d'extraction** : plafond commun aux copies de travail et aux copies DOS tirées d'un `.7z`, `[library]
  archive_cache_mb` (**défaut 2000, minimum 1000**, absente = défaut ; décisions du 2026-11-24 et du 2026-11-26).
  **Éviction LRU** (décision de l'utilisateur du 2026-11-27) **seulement** des copies DOS ci-dessus et des dossiers de
  disquettes créés par la 8.1 **depuis un `.7z`** (origine marquée dans un manifeste **v2**, écrit seulement pour un
  dossier dont toutes les entrées viennent d'un `.7z`, sans disque ajouté du menu ; tout autre dossier garde le
  manifeste v1 **octet pour octet**, lisible par la 7.6 et la 8.0) et **intacts** (taille et CRC32 de chaque entrée
  égaux à l'en-tête, aucun fichier en plus que le manifeste et `<jeu>.m3u`). Un **verrou par jeu**
  `<saves>/<core>/.<jeu>.disks.lock`, hors du dossier de copies et jamais supprimé, est pris par le lanceur avant
  toute inspection : en exclusif pour créer ou compléter le dossier, puis en partagé pendant toute la session (deux
  instances du même jeu restent possibles, comme aujourd'hui), en exclusif par l'évinceur pendant vérification et
  suppression (critère et détails au design §3.2) ; l'évinceur tire le verrou du nom de jeu écrit dans le manifeste
  v2, jamais du nom du dossier (v2 sans ce nom, ou verrou impossible à ouvrir : dossier gardé) ; un lanceur sans
  verrou ne lance que depuis un dossier v1 ; sinon il **demande confirmation** (« Jouer quand même » / « Annuler » :
  ce que le jeu écrit sera perdu en quittant) puis extrait dans un dossier temporaire privé (T2-7). Tout dossier
  temporaire de contenu porte un fichier verrouillé pendant la partie : le nettoyage des 24 h le saute. Ranger un jeu,
  ou annuler, garde la date de dernière utilisation (T2-4). Plafond commun à tous les cores. Les copies des versions
  7.x et 8.0 et toute copie tirée d'un `.zip` ne sont **jamais supprimées** : le contrat de `media.rs` (« les
  anciennes copies et la progression qu'elles portent ne sont jamais modifiées ni supprimées ») reste vrai pour elles.
  Si les copies non évinçables et la taille à extraire dépassent à elles seules le plafond, **rien n'est évincé** :
  l'extraction a lieu quand même et le Journal conseille d'augmenter le cache (T2-11). **Amendement du 2026-12-25
  (8.1.1)** : les CD extraits, d'un `.zip` comme d'un `.7z`, comptent dans ce plafond et sont évinçables selon leur
  propre règle (« 8.1.1 » ci-dessous) ; pour un nouveau CD, « rien n'est évincé » ne vaut que pour les disquettes et
  les copies DOS. Critère et suppression :
  relecture `reviewer` **opus** (données de l'utilisateur).
- **Sauvegardes d'état et chemin des disquettes** (décision de l'utilisateur du 2026-12-24, à faire au #18) : puae et
  hatari retiennent le chemin des copies dans l'état et y écrivent après son chargement, même si un autre jeu l'occupe.
  1. Une copie dont le jeu a une sauvegarde d'état n'est **jamais évincée** (vérifié sous le verrou exclusif ; dossier
     d'états illisible : copie gardée).
     **Exception, copies DOS** (décision de l'utilisateur du 2026-12-24) : la copie `from-7z` d'un jeu DOS peut être
     évincée même si le jeu a une sauvegarde d'état. Elle est refaite au même endroit avec le même contenu, et la
     progression est dans le `.pure.zip`.
  2. L'état note le dossier de travail dans son en-tête ; chargement **refusé**, avec une explication, si ce n'est pas
     celui de la session, dossier de sauvegardes déplacé compris.
     « Réinitialiser les disquettes » recrée souvent le dossier au même chemin : une marque cachée
     `.<dossier>.reset`, posée à côté sous le verrou avant la suppression, entre dans la note ; les états faits avant sont
     donc refusés aussi. L'éviction ne change pas cette marque.
  3. État sans cette note (fait avant la règle) : **confirmation**, « Non » par défaut, pour l'Amiga et l'Atari ST
     seulement.
- **Registre des jeux et éviction** (relecture du 2026-12-24) : une copie n'est évincée que si le registre d'identités
  est lisible et contient son jeu. Registre perdu, le nom du dossier peut être la seule trace du nom des sauvegardes.
  Amendement du 2026-12-25 (8.1.1) : sans objet pour un CD extrait, dont le dossier ne porte pas le nom du jeu.
- **Un dossier `.disks` n'est jamais visible sans son manifeste** (relecture du 2026-12-22, bloquant B1) : sans lui, le
  code le prend pour un dossier ancien et ne voit plus les `(n).disks` suivants ni leur progression. Création, sous
  verrou exclusif : dossier caché, copies, manifeste, puis renommage. Suppression : renommage en dossier caché, puis
  effacement ; renommage impossible ⇒ rien n'est touché. Vaut pour tous les formats : le défaut existe déjà pour le
  `.zip`. Toute session en copie de travail prend le verrou par jeu (design §3.2).
- **puae / VICE** (Amiga, C64 ; aussi CPC, Atari ST) : **emu-rust extrait** un `.7z` qui contient des images
  acceptées (décision du 2026-11-24) ; les tables des ADR 0017, 0018 (DOS)
  et 0019 sont mises à jour (2026-12-22, renvoi vers cette ADR).
- **Systèmes personnalisés (8.0)** (grill T1-2) : un `.7z` sous `roms/<id>/` est identifié et lancé comme un
  `.zip` de ce système, sans réglage par système (règle d'ADR 0025 §9 « Archives » étendue au `.7z`), avec la
  règle « transmis tel quel » ci-dessus.
- **Garde-fous de la 8.0** (ADR 0025 §5) : contrat **inchangé**. Le témoin de lancement est posé dans
  `App::build`, donc après la préparation : une extraction longue ou annulée n'est jamais prise pour un plantage du
  core. Pas d'essai à blanc pour une archive, comme pour un `.zip` : l'enfant `--dry-run-child` n'ouvre jamais de `.7z`.
- **Rangement** : voir « Recalage sur la 8.0 », point 3.
- Les téléchargements (cores, BIOS libres) restent en zip : pas de `.7z` côté réseau.
- **Graphe des crates inchangé** : lecture d'en-tête dans `emu-library`, extraction dans `emu-runtime` (sa propre
  dépendance, comme `zip`), `emu-ui` appelle `emu-library` pour les extensions. Aucun nouveau crate.

## Recalage sur la 8.0 (2026-11-27)

Contrats de référence : ADR 0025 (systèmes personnalisés, catalogue), ADR 0023 (rangement, **amendement du
2026-11-27**), `docs/design/v8.0-systemes-personnalises.md` (fichiers et lots PB0 à PB4). Ce paragraphe remplace
« Effet de la fusion (2026-11-25) » des versions précédentes de cette ADR. Fichiers et symboles **revérifiés le
2026-12-22** sur `main` (8.0.2).

1. **Catalogue dynamique** (ADR 0025 §1, lot PB1) : le scan et le plan de rangement lisent l'instantané du catalogue
   pris à leur départ (`&'static Catalog`) ; le lecteur d'archive ne consulte jamais le catalogue global en cours
   de route. La liste d'extensions d'un `.7z` se résout contre cet instantané, systèmes personnalisés compris.
2. **Schéma** : la base reste en **v8** (marque de scan `game.scan_pending` de la 8.0) ; **aucune migration**.
   `media` / `zip_media_agrees` servent aux `.7z` sans colonne nouvelle (nom gardé). Une base 8.1 reste lisible
   par la 8.0, **mais** un scan fait par la 8.0 ne voit pas les `.7z` et retire leurs lignes (favoris et jaquettes
   compris) : limite écrite dans le CHANGELOG et le guide d'essai 8.1.
3. **Rangement (ADR 0023 §4, amendée le 2026-11-27)** : un `.7z` est une unité **« fichier seul »** comme un `.zip`,
   déplacée telle quelle, jamais décompressée ; son système vient de la liste d'extensions de l'en-tête (même fonction
   que le scan). Un `.7z` chiffré (en-tête ou données), de méthode non prise en charge ou illisible : unité
   **inconnue**, laissée en place. **CD dans une archive** (grill Z1, T1-1 ; `.zip` et `.7z`, confirmé par
   l'utilisateur le 2026-11-27, **règles revues par l'utilisateur le 2026-12-24**, #18) : CRC32 + tailles des pistes
   `.bin` (le `.cue` est ignoré) lus dans l'en-tête. « Sûre » si la **piste 1** désigne un seul jeu du DAT (Redump) d'un
   seul système et qu'aucune autre piste n'en désigne un autre ; les pistes inconnues sont admises, car les DAT de
   libretro ne décrivent que la première. Nom exact de l'archive dans le DAT d'un seul système : « Sûre » si une piste
   reconnue correspond à ce jeu, « **Suggérée** » (décochée) si aucune piste n'est reconnue, car un même titre existe
   sur plusieurs consoles. Un nom présent dans les DAT de deux systèmes vaut si la piste n'en désigne qu'un ; une piste
   reconnue sous le nom exact d'un **autre** jeu rend l'unité « ambiguë » : les deux preuves se contredisent. Sinon
   « ambiguë » (l'utilisateur choisit) ; jamais « Sûre » par extension
   seule. Cette règle **amende ADR 0023 §4.3** (étape 3, « une image CD dans un zip reste refusée ») et ajoute
   l'exception du nom exact pour un CD archivé (amendement écrit le 2026-12-22, revu le 2026-12-24).
   Un `.bin` **seul** dans une archive, sans empreinte DAT ni en-tête Sega lisible, suit la même règle : ce peut être une
   piste de CD ou un BIOS. L'en-tête n'est lu que dans un `.zip` (un `.7z` n'est jamais décompressé au rangement).
   **Amendement du 2026-12-25 (8.1.1)** : ces règles ne valent plus pour un CD reconnu injouable. Restent **en place**
   (unité « inconnue »), même si la piste 1 est reconnue ou si le nom est exact : des pistes de CD reconnues (DAT ou
   en-tête) sans leur `.cue`, une archive à plusieurs CD, et tout autre CD que le lancement refuse (`.cue` sans piste,
   deux fichiers de même nom, plus de 2 Gio ; design §9.3.2). Des `.bin` sans `.cue` que rien ne reconnaît gardent la
   règle ci-dessus (« Suggérée » ou « ambiguë »).
   Collisions : taille et CRC32 du fichier entier. **Journal inchangé** : le rangement ordinaire écrit toujours la version 1, la bascule la version
   2 (ADR 0023, amendement du 2026-11-27), sans ligne nouvelle dans l'une ou l'autre ; les copies extraites suivent
   par `relocate_identities` (aller et annulation), qui doit garder le format du manifeste (v1 ou v2) et `last_used` ;
   une copie DOS ne dépend pas du chemin source ; l'éviction LRU n'est jamais écrite au journal. Extraction et
   rangement s'excluent dans les deux sens (champ nouveau de `Busy`).
4. **Ordre de démarrage** (ADR 0025 §13) : **inchangé**. Le nettoyage des dossiers temporaires de plus de 24 h existe
   depuis la 8.0.1 ; il saute désormais un dossier en cours d'usage. Pas d'autre étape de nettoyage : l'écriture
   atomique existante ne laisse un temporaire `.<nom>.tmp-<pid>` qu'après un arrêt brutal ; il est remplacé à la
   prochaine écriture du même nom par un processus de même pid, et rend son dossier non intact (jamais évincé).
5. **Contrat 7.5** : `firmware_advice` inchangée ; erreurs d'extraction (`ArchiveError`, non exhaustif) rendues
   par `Dialog::Message` avec bouton « Copier » et écrites au Journal, **sans chemin complet** (règle 8.0.1 : texte
   copié = texte affiché) ; l'annulation n'est pas une erreur.
6. **Thème 7.3** : barre de progression et bouton « Annuler » en `theme::`, aucun `Color32` brut.

## 8.1.1 — CD archivés (repoussé, grill T1-4)

Décision du 2026-11-24 gardée, livrée en **8.1.1** : un CD archivé (`.zip` ou `.7z`) est **proposé à
l'extraction** au lancement, place et temps annoncés, ou annulation expliquée ; cache libéré par LRU des copies
évinçables (même critère qu'en 8.1) s'il manque de la place ; plus gros que le plafond entier : refus « augmentez
le cache dans les Réglages » (T1-3) ; l'extraction reste dans le cache, jamais dans `roms/` (Z2) ; sonde
`32X Initial Program` sur la copie extraite avant le choix du core, résultat écrit par `Library::set_needs_32x`.
Conception : design §9.3 (borne de taille d'archive à revoir pour les gros CD).

**Précisions du 2026-12-25** (grill tour 3, #20 ; elles priment sur le paragraphe ci-dessus) :

- **Un seul CD par archive** : une archive à plusieurs CD est refusée avec une explication ; des CD en archives séparées
  restent des jeux séparés, sans changement de disque en jeu.
- **Contenu** : tout ce que le système lit hors archive (`.cue` et ses pistes, `.iso`, `.chd`, `.pbp`), sauf `.m3u`.
- **Système** : dossier, puis CRC de la première piste lu dans l'en-tête ; sinon « fichiers non classés ». Le scan
  n'extrait pas.
- **Demande** à chaque extraction nécessaire, avec la taille exacte et sans durée chiffrée ; aucune si le CD est déjà
  extrait. En ligne de commande : extraction directe, taille et progression affichées.
- **Éviction** : un CD extrait n'est jamais modifié, il est donc toujours évinçable sauf pendant la partie, **même si le
  jeu a une sauvegarde d'état**, à la différence des disquettes. Condition : réextraction au même chemin, vérifiée avec
  les vrais cores. **Exception** (amendement du 2026-12-25) : un CD dont le dossier contient un fichier ajouté par
  l'utilisateur (ex. un `.sbi`) est gardé, à l'éviction comme à la suppression demandée dans les Réglages, et compte
  toujours dans le cache ; `.DS_Store`, `Thumbs.db` et `desktop.ini` ne comptent pas comme ajoutés (design §9.3.6).
- **Place** : CD plus gros que le plafond entier refusé (T1-3) ; copies à garder qui font dépasser le plafond :
  extraction quand même, signalée dans la fenêtre et au Journal (T2-11). Pas de contrôle préalable de la place libre.
  Amendement du 2026-12-25 : dans ce cas, les anciens CD évinçables partent quand même, du moins récemment utilisé au
  plus récent ; les disquettes et les copies DOS restent toutes (design §9.3.13, décision 5).
- **Bornes** : 2 Gio pour l'archive et 2 Gio pour le CD extrait. Les 512 Mio par fichier restent pour les cartouches.
- **Réglages** : bouton « Supprimer les CD extraits », avec la place occupée ; le CD d'une partie en cours est gardé,
  ainsi qu'un CD auquel l'utilisateur a ajouté un fichier (amendement du 2026-12-25).

## Effet sur chaque système livré

| Système | Effet en 8.1 |
|---|---|
| megadrive, snes, nes, gb, gbc, gamegear, mastersystem, gba, 32x | change : `.7z` de cartouche reconnu au scan (CRC d'en-tête) et extrait au lancement comme un zip (passé tel quel seulement si le core liste `7z`) |
| atarist | change : `.7z` de disquettes extrait en copie de travail (écritures gardées), regroupement et ordre comme le zip |
| amiga | change : `.7z` extrait par emu-rust (plus transmis à puae) ; table de l'ADR 0017 mise à jour |
| cpc | change : `.7z` extrait par emu-rust (cap32 ne lit pas d'archive) |
| c64 | change : `.7z` extrait par emu-rust (plus par VICE dans `TEMP`) ; table de l'ADR 0019 mise à jour |
| dos | change : un `.7z` de jeu DOS suit la règle du zip au scan et au rangement (« suggérée », contenu) ; au lancement, passé tel quel si `dosbox_pure` liste `7z`, sinon converti en entier en `.zip` dans le cache DOS ; table de l'ADR 0018 mise à jour |
| megacd | inchangé au lancement : CD archivé (zip ou `.7z`) **refusé** comme aujourd'hui, extraction en **8.1.1** ; change au rangement : CD dans une archive « Sûre » si la piste 1 est reconnue par le DAT, « Suggérée » si seul le nom l'est, sinon « ambiguë » ; en 8.1.1, pistes reconnues sans `.cue` et archive à plusieurs CD laissées en place (amendement du 2026-12-25) |
| psx | idem megacd (8.1.1 : gros CD, place annoncée) |
| 3do | idem megacd |
| systèmes personnalisés (8.0 : Atari Lynx, PC Engine, Atari 2600…) | change : `.7z` sous `roms/<id>/` identifié et lancé comme un `.zip` du système (passé tel quel seulement si le core liste `7z`, `need_fullpath` respecté) ; aucun réglage par système |

Sans `.7z` dans la bibliothèque, rien ne change (sauf le rangement d'un CD dans un `.zip`, voir design §9.1).

## Conséquences

`.7z` de cartouches et de disquettes jouables, sauvegardes persistantes pour les disquettes ; nouvelle dépendance
épinglée à surveiller (`unsafe` de `lzma-rust2`, montées de version par lot dédié avec fuzz) ; coût CPU et disque
des archives solides sur le Mac de test (2 cœurs, 8 Go, SSD presque plein : plafond du cache, éviction limitée aux
copies `.7z` intactes et aux copies DOS) ; jusqu'à 264 Mio de mémoire pendant un décodage ; tables 0017 / 0018 / 0019
et ADR 0023 §4.3 amendées ; aucune migration
(schéma v8). Limites écrites dans le CHANGELOG et le guide d'essai 8.1 : CD archivé toujours refusé au lancement
(extraction en 8.1.1) ; un `.7z` DOS occupe la place d'une copie décompressée ; `.7z` DOS non accepté dans un `.m3u` ;
`.7z` en zstd, lz4 ou brotli non reconnus ; volumes `.7z.001` ignorés ; un scan par
la 8.0 retire les lignes des `.7z` ; pas de vérification préalable de la place libre ; plafond du cache dépassable
par les copies non évinçables ; un jeu déjà joué en `.zip` puis lancé en `.7z` ne reprend pas ses sauvegardes.
