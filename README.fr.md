# QuotaRing

[English](README.md) · **Français**

Suivez la consommation de **toutes vos IA** depuis la barre des tâches (Windows, macOS, Linux) :
une icône en jauge, une carte par compte, plusieurs comptes par IA.

> Projet indépendant, non affilié à Anthropic, Google, OpenAI ni à aucun autre fournisseur.
> Tout reste sur votre ordinateur : pas de serveur, pas de compte, aucune statistique envoyée.

## Ce qui est pris en charge

| IA | Ce qui s'affiche | Comment |
|---|---|---|
| **Claude Code** (abonnement) | Tokens 5 h / jour / 7 jours | Journaux locaux de chaque compte (fiable) |
| | Limites 5 h et 7 jours en % | *Expérimental, désactivé par défaut* : point d'accès Anthropic non documenté |
| **Gemini (Antigravity CLI)** et tout outil capable d'écrire un fichier | Limites en %, remise à zéro | Fichier de quota JSON (voir `docs/quota-file.md` (en anglais)) |
| API Anthropic, OpenAI, OpenRouter… | — | Prévu |

### Vous n'utilisez que Claude Desktop ?

Les tokens s'affichent sans rien faire (Claude Desktop écrit les mêmes journaux locaux). Les **limites 5 h / 7 jours en %**
demandent l'outil en ligne de commande Claude Code (`claude`), connecté une fois : QuotaRing lui demande de renouveler la
connexion quand elle expire, sans jamais toucher au token. Sans lui : les tokens, mais pas les pourcentages.

## Ajouter un compte

Bouton **+ Ajouter un compte** :

- **Claude Code** : l'appli repère les dossiers de connexion existants. Pour un nouveau compte, elle crée un dossier
  et ouvre un terminal où vous tapez `/login` (elle ne voit jamais votre mot de passe).
- **Fichier de quota** : indiquez le fichier JSON qu'un outil met à jour.

Double-clic sur le nom d'un compte pour le renommer, changer sa couleur ou le retirer.

## Format du fichier de quota

```json
{
  "ts": "2026-12-06T21:00:00Z",
  "plan": "Pro",
  "buckets": [
    { "label": "Hebdomadaire", "used_pct": 20, "resets_at": "2026-12-13T09:56:55Z" }
  ]
}
```

Le format du statusline d'Antigravity CLI (`quota` / `remaining_fraction`) est aussi compris.

## Développer

Prérequis : [Rust](https://rustup.rs), Node.js, et les [prérequis Tauri](https://tauri.app/start/prerequisites/).

```powershell
npm install
npm run dev      # lance l'appli
npm run build    # fabrique l'installeur
```

Chaque IA est un module dans `src-tauri/src/providers/` : ajouter une IA = ajouter un fichier et une ligne dans `providers/mod.rs`.

## Limites connues

- Linux : sous GNOME, l'icône de la barre demande l'extension « AppIndicator ».
- macOS : les limites en direct de Claude Code lisent un fichier qui n'existe pas sur Mac (Trousseau) : tokens seulement pour l'instant.
- Les installeurs ne sont pas signés : Windows (SmartScreen) et macOS (Gatekeeper) affichent un avertissement au premier lancement.

## Licence

MIT
