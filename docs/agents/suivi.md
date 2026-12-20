## Suivi pendant un développement

Dès qu'un développement démarre (premier agent lancé ou première modification de code), la session principale crée
**sans attendre qu'on le lui demande** un cron de session (`CronCreate`, toutes les 10 min, minutes hors :00/:30) qui
exécute `scripts/status.sh` (+ `git status --short`) et affiche : tableau **Ressources** (CPU interprété, température /
bridage thermique, mémoire dispo, disque libre, `target/`, processus cargo/rustc ; alerte si mémoire < 1 Go,
disque > 95 %, CPU bridé ou ≥ 90 °C), tableau **Agents**
(agent | modèle | tâche | ✅ / ⏳ / ❌, + CI de la PR ouverte via `gh pr checks`), **Étape du plan** sur une ligne, **Prochaine action**. Vérifier d'abord avec `CronList`
qu'il n'existe pas déjà (les crons meurent avec la session).
