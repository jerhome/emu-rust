# Documentation du domaine

Comment les skills d'ingénierie consomment la documentation du domaine de ce dépôt (contexte unique).

## À lire avant d'explorer

- **`docs/glossaire.md`** : le glossaire du projet (pas de `GLOSSARY.md` à la racine).
- **`docs/adr/`** : lire les ADR qui touchent la zone concernée ; elles font autorité.

Si l'un de ces fichiers manque, continuer sans le signaler. Le skill `/domain-modeling` les crée au besoin quand des termes ou décisions sont tranchés.

## Structure

```
/
├── docs/glossaire.md
├── docs/adr/
│   ├── 0001-...
│   └── ...
└── crates/
```

## Employer le vocabulaire du glossaire

Quand une sortie nomme un concept du domaine (titre de ticket, proposition de refonte, hypothèse, nom de test), utiliser le terme tel que défini dans `docs/glossaire.md`, sans dériver vers des synonymes que le glossaire écarte. Un concept absent du glossaire est un signal : soit on invente un langage que le projet n'emploie pas, soit il y a un vrai manque à noter.

## Signaler les conflits avec une ADR

Si une sortie contredit une ADR existante, le dire explicitement plutôt que passer outre :

> _Contredit l'ADR 0007 (...), mais mérite d'être rouvert parce que…_
