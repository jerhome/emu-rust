# Glossaire — emu-rust

Termes propres à emu-rust employés dans nos échanges (validé le 2026-11-25). Les termes communs à tous les projets
perso sont dans `../agents-home/docs/glossaire.md`.

## Émulation

| Terme | Sens |
| --- | --- |
| Core | Un émulateur libretro existant (`.dll`, `.so`, `.dylib`) qu'emu-rust charge pour faire tourner un système (ex. genesis_plus_gx, picodrive, swanstation). emu-rust n'écrit jamais son propre émulateur. |
| Core recommandé / core utilisé | Le core proposé par défaut pour un système ; celui que tu as choisi dans « Core utilisé » (écran Cores). |
| Buildbot | Le serveur de libretro d'où emu-rust télécharge les cores et leurs fiches `.info`. |
| Fiche `.info` | La fiche d'un core sur le buildbot : nom, systèmes, extensions, BIOS attendus. |
| Système | Une machine que la bibliothèque connaît (Mega Drive, Amiga, PlayStation…), avec son dossier `roms/<système>/`. |
| Système officiel / personnalisé | Officiel : livré et essayé avec emu-rust (17 aujourd'hui). Personnalisé (8.0) : une machine que tu ajoutes toi-même depuis l'application, marquée « non testé ». |
| Pré-testé | Label d'une machine dans la liste « Ajouter un système non testé… » et sur la fiche du core (8.6). « Pré-testé manuellement » (vert) : une personne y a joué avec ce core. « Pré-testé automatiquement » (jaune) : des essais sans joueur ont fait tourner au moins un jeu ou un disque. Une machine n'en a qu'un, et ne devient pas officielle pour autant. |
| Ordinateur ajouté | Une machine personnalisée qui se comporte comme un ordinateur : clavier complet, souris, disquettes ou cassettes, copie de travail (8.6). |
| Bascule | Le passage d'une machine que tu as ajoutée vers le système officiel quand emu-rust la prend en charge ; toujours proposée, jamais automatique. |
| Soft | Le programme entier, jeu ou logiciel (ex. Night Trap, SimCity, System 6.0.8), quel que soit son nombre de supports. |
| ROM | Le contenu d'un support du soft, copié dans un fichier (`.md`, `.adf`, `.cue`…). Tu les fournis ; emu-rust n'en télécharge que du domaine public ou homebrew. |
| Support | Ce qui contenait la ROM à l'origine. Dans l'ordre chronologique : les cassettes, puis les disquettes et les cartouches, puis les CD et DVD. On désigne souvent une ROM par son support (« une ROM cartouche », « les ROMs disquette »). |
| BIOS | Le programme d'origine d'une machine, requis par certains cores (Mega CD, PlayStation). Tu le fournis, emu-rust vérifie son empreinte et ne le télécharge jamais, sauf BIOS libres (EmuTOS). |
| BIOS intégré (Builtin) | Un BIOS de remplacement déjà inclus dans le core (ex. HLE de la PlayStation) : utilisé si tu n'as pas le tien, avec un avertissement. |
| Fichier d'origine | Un fichier facultatif qui améliore un core (ex. `gba_bios.bin`, ROM Roland MT-32) ; sans lui le jeu marche quand même. |
| Alias de région | Une autre révision de BIOS PlayStation que tu importes, copiée sous le nom que le core attend pour sa région. |
| Core résident | Un core qui reste chargé en mémoire d'un jeu à l'autre (ADR 0022). |
| Rendu logiciel / matériel | Logiciel : le core dessine l'image lui-même (tout jusqu'à la 8.x). Matériel (11.0) : il dessine avec la puce graphique (OpenGL ; DirectX ou Vulkan si besoin), pour la 3D et la haute résolution. |

## Bibliothèque et rangement

| Terme | Sens |
| --- | --- |
| Bibliothèque | L'écran principal et sa base (`library.sqlite`) : tes jeux, favoris, historique, jaquettes. |
| Scan | La lecture de `roms/` qui ajoute, met à jour ou retire les jeux de la bibliothèque. |
| Identification | Reconnaître un jeu : par son contenu (empreinte comparée à un DAT), sinon par son nom de fichier. |
| DAT | Une liste de référence des jeux d'un système avec leurs empreintes (No-Intro, Redump, TOSEC, libretro-database). |
| Jaquette | L'image d'un jeu dans la bibliothèque, prise sur libretro-thumbnails (miroir GitHub d'abord). |
| Rangement | Le bouton « Ranger les ROMs… » (7.6) : déplace les jeux déposés en vrac vers `roms/<système>/`, après un aperçu et ton accord ; annulable. |
| Aperçu / rapport | Ce que le rangement compte faire (rien n'est déplacé) ; ce qu'il a fait (déplacés, laissés en place, erreurs), copiable. |
| Unité | Ce que le rangement déplace d'un bloc : un soft et tous ses fichiers (ex. un `.cue` et ses `.bin`). |
| Journal de rangement | Le fichier qui note chaque déplacement, pour annuler ou reprendre un rangement interrompu. |
| Journal (page) | La page « Journal » de l'application (7.5, ouverte depuis le pied de page) : les messages, avertissements et erreurs, filtrables et copiables. |
| Marque CD 32X | L'indication qu'un jeu Mega CD est un CD 32X : par le disque ou son nom (7.4), ou mise à la main (clic droit ou touche X, 7.5) ; impose picodrive. |
| Pied de page | La ligne du bas de chaque écran et du menu en jeu : version, « dev by claude@jerhome », bouton Journal. |

## Médias et lancement

| Terme | Sens |
| --- | --- |
| Média | Une des ROMs d'un soft à plusieurs supports (un disque, une disquette, une cassette parmi d'autres) ; ils sont regroupés en une seule vignette. |
| Jeu multi-disques | Un soft en plusieurs médias (ex. Night Trap, deux `.chd`), regroupé en une seule vignette. |
| `.m3u` | Une liste de lecture des disques d'un jeu, donnée au core. |
| Changement de disque (disk control) | Le passage au disque suivant pendant le jeu, par le menu en jeu ; pour certains cores, il remplace le `.m3u`. |
| `.cue` / `.bin` / `.chd` | Formats d'image de CD : une description et ses pistes ; ou un seul fichier compressé (reconnu par son nom). |
| Menu en jeu | Le menu ouvert pendant une partie (Ctrl droit ou bouton PS) : sauvegardes, disques, derniers messages. |
| Sauvegarde (SRAM / carte mémoire) | La sauvegarde faite par le jeu lui-même (`saves/<core>/<jeu>.srm`), propre à chaque core. |
| Save state (état sauvegardé) | Une photo complète de la partie à un instant, faite par emu-rust, rechargeable. |
| Image d'un état | La petite image du jeu enregistrée avec un état sauvegardé et montrée dans le menu en jeu. À ne pas confondre avec la jaquette. |
| Input mode (mode d'entrée) | Comment tes touches ou ta manette sont données au core (Joystick, DualShock, clavier complet). |
| Profil de touches | Les touches réglées pour un core et un style de manette. |
| Noms des boutons du core | Les noms qu'un core donne aux boutons de sa manette (« Option 1 », « Pause »), montrés à côté du bouton dans l'écran des touches d'un système personnalisé (8.0.2). Sans nom annoncé, le bouton garde son nom générique (A, B, X, Y…). |
| Dry run (essai à blanc) | Pour une machine ajoutée (8.0) : un lancement caché et court du jeu, avant le premier vrai lancement, pour vérifier que le core ne plante pas. |
| Haute résolution (HD) | Le rendu PlayStation agrandi (×2 à ×8) par swanstation en rendu matériel (11.0). |
| Mesurer 60 s | La mesure de fluidité du menu en jeu (9.0) : images par seconde et saccades, dans un rapport copiable. |

## Archives (8.1)

| Terme | Sens |
| --- | --- |
| Copie de travail | La copie d'un jeu, tirée d'une archive (`.zip`, `.7z`) ou d'une disquette non archivée, qu'emu-rust fait au lancement et garde d'une partie à l'autre : le core y écrit (disquettes, sauvegardes) sans jamais toucher au fichier d'origine. Les cartouches d'une machine ajoutée en ont une aussi (8.6) : elle est retirée à la fin de la partie si le jeu n'y a rien écrit. |
| Copie DOS d'un `.7z` | Le `.zip` complet qu'emu-rust fabrique à partir d'un jeu DOS en `.7z`, quand le core ne lit pas ce format. Il peut être supprimé sans perte : la progression est enregistrée à part. |
| Cache d'extraction | La place disque réservée aux copies de travail, aux copies DOS tirées d'un `.7z` et aux CD extraits (2 Go par défaut, réglable). Quand il faut de la place, les moins récemment utilisés sont retirés : les CD extraits et les copies DOS toujours, les disquettes seulement si elles viennent d'un `.7z` et si le jeu n'y a rien écrit. |
| Préparation | L'extraction ou la conversion d'un `.7z` avant de démarrer l'émulateur, avec une barre de progression et « Annuler ». |
| Archive solide | Une archive `.7z` compressée d'un seul bloc : pour en sortir un fichier il faut décoder tout ce qui le précède, d'où une extraction lente la première fois. |
| CD archivé | Un CD (`.cue` et ses pistes, `.iso`, `.chd`, `.pbp`) rangé seul dans un `.zip` ou un `.7z`. Refusé au lancement jusqu'à la 8.1.1, qui propose de l'extraire. |
| CD extrait | La copie d'un CD archivé, gardée dans le cache d'extraction pour y jouer. À la différence d'une copie de travail, le jeu n'y écrit jamais : elle peut toujours être supprimée, sauf pendant la partie, puis refaite. |

## Interface en anglais (8.2)

| Terme | Sens |
| --- | --- |
| Langue de l'interface | La langue des textes d'emu-rust à l'écran : français ou anglais (US), au choix. À ne pas confondre avec la langue du système. |
| Langue du système | La langue réglée dans Windows, macOS ou Linux. Elle choisit la langue de l'interface à la première installation, et toujours celle des machines émulées (EmuTOS, claviers). |
| Cause (d'une erreur) | La fin d'un message d'erreur, qui dit ce qui a échoué dans le détail ; toujours en anglais. Le début, traduit, dit ce qui n'a pas marché (« Lancement impossible »). |

Termes employés dans l'interface anglaise :

| Français | Anglais |
| --- | --- |
| Bibliothèque | Library |
| Core | Core |
| Save state (état sauvegardé) | Save state |
| Emplacement (d'un état) | Slot |
| Image d'un état | State picture |
| Manette | Controller |
| Jaquette | Cover |
| Journal (page) | Log |
| Ranger les ROMs | Organize ROMs |
| Système personnalisé | Custom system |
| Copie de travail | Working copy |
| Cache d'extraction | Extraction cache |
| Touche hôte | Host key |

## Confort au quotidien (8.3)

| Terme | Sens |
| --- | --- |
| Volet | La zone du bas de la bibliothèque : actions attendues, état en cours, notes sur le jeu choisi, aide des touches. Repliable sur une seule ligne. À ne pas confondre avec le pied de page. |
| Infos | La fenêtre qui décrit un jeu : système, core utilisé, façon dont il a été reconnu, région, marque 32X, fichiers. |
| Signal | Le symbole ⚠ et son texte court, sur un onglet ou sur le volet replié : quelque chose attend une action. |
| Nom de secours | Un nom plus court essayé quand une jaquette est absente sous le nom complet du jeu : sans les langues, puis sans la révision. |
| Jaquette témoin | Une jaquette dont l'existence est connue, demandée à une source pour savoir si ses absences sont vraies ou si elle est en panne. |

## Machines à CD ajoutées (8.4)

| Terme | Sens |
| --- | --- |
| Piste de données | La piste d'un CD qui contient le programme du jeu ; les autres sont de la musique. C'est souvent la première, mais la deuxième sur PC Engine CD. Son empreinte sert à reconnaître le CD. |
| Définition | La description d'un système personnalisé : nom, dossier, extensions, cores, sources de reconnaissance. Ni jeu, ni core, ni BIOS. |
| Export / import | Le passage d'un système personnalisé d'un poste à l'autre, par un fichier : sa définition, les touches et les options de son core. |

## Arcade (8.5)

| Terme | Sens |
| --- | --- |
| Liste d'arcade | La liste des jeux qu'un core d'arcade connaît : pour chaque nom de `.zip`, le titre, les fichiers attendus, le jeu parent et le BIOS requis. Chaque core a la sienne. |
| Core retenu | Le core que l'utilisateur a choisi de garder pour un jeu d'arcade (« Retenir pour ce jeu »). Sans lui, c'est le choix automatique. |
| Choix automatique | Le core qu'emu-rust prend seul : celui qui trouve tous les fichiers du jeu, FinalBurn Neo à égalité. |
| Marque (d'arcade) | La pastille d'une vignette qui dit ce que le core du jeu ne trouve pas : « BIOS absent », « jeu parent absent », « autre version », « non pris en charge », « nom à corriger ». Pas de marque : tout est là, ou emu-rust ne sait pas. |
| Sons à part | Une deuxième archive de sons que quelques jeux lisent, fournie par l'utilisateur. |
| Partie gratuite | Le réglage de la borne qui permet de jouer sans mettre de pièce. |
| Jeu parent / variante | Le parent est la version de référence d'un jeu d'arcade ; une variante (autre région, révision, copie) peut avoir besoin des fichiers du parent pour démarrer. |
