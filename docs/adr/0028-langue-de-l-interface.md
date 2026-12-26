# 0028 — Langue de l'interface

Statut : **acceptée** le 2026-12-25 (grill du ticket #23). Version **8.2**, branche `wip-8.2`. Décisions de
l'utilisateur : `docs/specs/v8.2-anglais-grill.md`, qui prime en cas d'écart.

## Contexte

Toute l'interface est en français. La 8.2 ajoute l'anglais (US). Environ 760 textes sont regroupés dans les `text.rs`,
mais environ 470 autres sont écrits ailleurs, dont ceux des crates du dessous (`emu-library`, `emu-assets`,
`emu-runtime`). Leurs erreurs portent souvent un message libre, affiché tel quel à la suite d'une phrase d'`emu-ui`.
Une ligne du Journal est la même dans la page Journal, le fichier `logs/emu-rust.log` et le terminal.

## Décision

- **Seul `emu-ui` connaît la langue de l'interface.** Les autres crates n'écrivent qu'en anglais.
- **Écran** : les textes de l'interface existent en français et en anglais. La **cause** d'une erreur, quand elle vient
  d'une autre crate, du système ou d'un core, s'affiche en anglais dans les deux langues.
- **Journal et terminal** : toujours en anglais, sans réglage.
- **Un texte de l'interface sans ses deux versions ne compile pas** ; pas de repli sur l'autre langue.
- La langue change immédiatement, sans redémarrage.
- La langue de l'interface ne change ni une partie, ni une sauvegarde, ni une option de core : les machines émulées
  suivent toujours la langue du système.

## Forme retenue (contrat du 2026-12-25, `docs/design/v8.2-langue.md`)

- Les deux versions d'un texte sont écrites côte à côte dans le code (`Tr::new`, `tr!`) et la langue est un
  **paramètre**, jamais une valeur globale au processus ; pendant le dessin, elle est rangée dans le contexte egui.
- Un message qui va aussi au Journal porte ses deux versions (`Message`) : la langue de l'interface à l'écran, l'anglais
  au Journal.
- Exception à « les autres crates n'écrivent qu'en anglais » : les libellés des fichiers de données (BIOS), et les
  quelques textes fixes qui les accompagnent, sont exposés par `emu-assets` en deux versions (`LocalizedText`). `emu-ui`
  choisit.

## Options écartées

- **Traduire toutes les causes, ou seulement celles où l'utilisateur peut agir** : il faut remplacer des dizaines de
  messages libres par des types. L'utilisateur juge l'anglais suffisant (2026-12-25).
- **Deux textes dans chaque crate** : textes dispersés dans cinq crates.
- **Journal dans la langue de l'interface** : la même ligne va au terminal, voulu en anglais uniquement.
- **Fichiers de traduction modifiables** : aucune autre langue prévue, et un oubli ne se verrait plus à la compilation.

## Conséquences

- L'interface française perd des explications qu'elle donne aujourd'hui en français (archive protégée par un mot de
  passe, raisons du rapport de rangement) : elles passent en anglais. Une cause peut être traduite plus tard, une par
  une.
- **Exception, 2026-12-26** : quand `emu-ui` écrit lui-même la phrase (type d'erreur reconnu), surtout avec un conseil
  (cache trop petit, disque plein, CD en archive refusé), elle a ses deux versions, comme tout texte de l'interface. Seul le
  texte libre venu d'une autre crate, du système ou d'un core reste en anglais.
- Un conseil qui demande une action de l'utilisateur ne peut plus être donné seulement au Journal : `emu-ui` l'affiche
  aussi à l'écran, traduit.
