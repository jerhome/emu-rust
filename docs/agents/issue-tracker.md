# Suivi des tickets : GitHub

Les tickets et spécifications vivent dans les GitHub Issues de `jerhome/emu-rust`. Utiliser la CLI `gh` (le dépôt est déduit du clone).

## Commandes

- Créer : `gh issue create --title "..." --body "..."` (heredoc pour un corps multiligne).
- Lire : `gh issue view <n> --json number,title,body,labels,comments`.
- Lister : `gh issue list --state open --json number,title,body,labels,comments` avec `--label` / `--state` selon le besoin.
- Sous-ticket : `gh issue create --parent <parent> ...` ou `gh issue edit <parent> --add-sub-issue <enfant>` ; sinon `Part of #<parent>` en tête du corps.
- Commenter : `gh issue comment <n> --body "..."`.
- Étiquettes : `gh issue edit <n> --add-label "..."` / `--remove-label "..."`.
- Fermer : `gh issue close <n> --comment "..."` (en pratique, voir les règles du dépôt ci-dessous).

## Règles du dépôt

- **Pas de pull request** : une branche par version (voir « Git » dans `CLAUDE.md`).
- **Un ticket se ferme par un commit « Closes #n »** sur la branche de version ; la session principale fusionne ensuite cette branche dans `main`.
- **Chaque ticket indique l'agent de crate qui le fait** : `libretro-ffi`, `runtime-av`, `library-assets`, `ui`, `platform-build`. Si le ticket touche une interface entre crates, `architecte` passe d'abord.
- **Dépendances** : liens natifs GitHub « blocked by » (`gh api --method POST repos/jerhome/emu-rust/issues/<enfant>/dependencies/blocked_by -F issue_id=<id-base-de-données-du-bloquant>`, l'id étant celui de `gh api repos/jerhome/emu-rust/issues/<n> --jq .id`). Un ticket est débloqué quand tous ses bloquants sont fermés. À défaut, ligne `Blocked by: #<n>` en tête du corps.

## Pull requests comme surface de demande

**PRs as a request surface : no.** (`/triage` lit ce drapeau.)

## Quand un skill dit « publier dans le suivi »

Créer un ticket GitHub.

## Quand un skill dit « lire le ticket concerné »

Lire comme dans « Lire » ci-dessus.
