# POC : Évaluation de `HKUDS/CLI-Anything` sur l'API Kusanagi pour `opencode-ai`

**Issue** : [JZacharie/Kusanagi#198](https://github.com/JZacharie/Kusanagi/issues/198)  
**Date** : 2026-12-06  
**Décision** : **GO (ciblé)** — Adoption recommandée pour les APIs internes sans serveur MCP dédié (en priorité Proxmox, puis intégration légère dans `opencode`).

---

## 1. Architecture du wrapper CLI (`cli-anything-kusanagi`)

Le package [`cli-anything-kusanagi`](../cli-anything-kusanagi/) implémente le pattern [`HKUDS/CLI-Anything`](https://github.com/HKUDS/CLI-Anything) adapté à une API REST interne :

- **Zéro dépendance externe** : Python 3.10+ stdlib uniquement (`argparse`, `urllib.request`, `json`) pour une intégration immédiate dans les images minimales `opencode` sans surcoût de build.
- **Sous-commandes structurées par domaine** (15 commandes sur 8 groupes) :
  - `health check|doctor` (`/health`, `/api/doctor/quick`)
  - `system info|status|cache` (`/api`, `/api/system/status`, `/api/cache/stats`)
  - `k8s cluster|nodes|pods [--namespace NS]|pod-logs <ns> <pod> [--tail N]|gpu`
  - `argocd status`, `alerts list`, `security summary`, `cilium status`, `storage overview`
- **Sortie JSON déterministe** : `--json` (accepté avant ou après la sous-commande) retourne une enveloppe stable `{"ok": true, "endpoint": ..., "status_code": ..., "data": ...}` avec clés triées.
- **Codes de sortie explicites** : `0` (OK), `2` (arguments invalides), `3` (erreur réseau/timeout `KUSANAGI_CONNECTION_ERROR`), `4` (HTTP 4xx/5xx `KUSANAGI_API_ERROR`), `5` (JSON invalide `KUSANAGI_PARSE_ERROR`).
- **Auto-descriptif** : `--help` détaillé + `SKILL.md` embarqué (`cli_anything/kusanagi/skills/SKILL.md`).

---

## 2. Benchmark quantitatif avec `opencode-ai` (`v2.4.4`)

Protocole : 5 tâches de diagnostic exécutées via `opencode run --format json --auto --archived` contre l'instance sandbox `http://kusanagi-dev.kusanagi-dev.svc.cluster.local`, en comparant :
- **Baseline (`curl`)** : appels `curl` directs avec découverte via `GET /api`.
- **Treatment (`cli`)** : appels via `cli-anything-kusanagi --json` avec `--help`.

Script reproductible : [`cli-anything-kusanagi/benchmark/run_benchmark.py`](../cli-anything-kusanagi/benchmark/run_benchmark.py)  
Données brutes : [`cli-anything-kusanagi/benchmark/benchmark_results.json`](../cli-anything-kusanagi/benchmark/benchmark_results.json)

### Résultats agrégés (5 tâches × 2 modes)

| Métrique | Baseline (`curl`) | `cli-anything-kusanagi` | Écart |
| --- | ---: | ---: | ---: |
| Taux de succès global | 100% (5/5) | 100% (5/5) | = |
| Succès au 1er appel | 100% (5/5) | 100% (5/5) | = |
| Appels d'outils (total) | 28 | 24 | **-14.3%** |
| Erreurs de syntaxe / outil | 0 | 0 | = |
| Tokens d'entrée (moy.) | 18 081.4 | 21 972.2 | +21.5% |
| Tokens de sortie (moy.) | 928.4 | 699.8 | **-24.6%** |
| Tokens totaux (moy.) | 19 009.8 | 22 672.0 | +19.3% |
| Latence moyenne | 18 279.4 ms | 14 651.0 ms | **-19.9%** |

### Détail par tâche

| Tâche | Mode | Appels | Erreurs | Tokens totaux | Latence (ms) | Observation clé |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| `T1_health` | `curl` | 5 | 0 | 15 264 | 9 087 | 5 appels (découverte + checks) |
| `T1_health` | `cli` | 3 | 0 | 20 159 | 8 926 | 3 appels |
| `T2_cluster_nodes` | `curl` | 2 | 0 | 13 998 | 6 591 | Endpoint trivial déjà connu |
| `T2_cluster_nodes` | `cli` | 4 | 0 | 18 627 | 12 513 | Surcoût `--help` |
| `T3_pods_ns` | `curl` | 13 | 0 | 32 071 | 49 899 | **Paramètre `?namespace=` non découvert via `/api`** |
| `T3_pods_ns` | `cli` | 7 | 0 | 22 908 | 22 641 | **-54.6% latence, -28.6% tokens, filtrage exact** |
| `T4_cilium` | `curl` | 3 | 0 | 13 553 | 10 243 | — |
| `T4_cilium` | `cli` | 3 | 0 | 12 186 | 12 077 | -10.1% tokens |
| `T5_alerts_security` | `curl` | 5 | 0 | 20 163 | 15 577 | — |
| `T5_alerts_security` | `cli` | 7 | 0 | 39 480 | 17 098 | Lecture `--help` multi-groupes |

---

## 3. Analyse, limites & décision Go / No-Go

### Points forts observés
1. **Découvrabilité des paramètres** : sur `T3_pods_ns`, `curl` a nécessité 13 appels (49.9 s) sans trouver le query parameter `?namespace=kusanagi-dev`, alors que `cli-anything-kusanagi k8s pods --namespace kusanagi-dev` a exposé le contrat directement dans `--help` (7 appels, 22.6 s).
2. **Moins de tours agent & sortie plus concise** : `-14.3%` d'appels d'outils, `-19.9%` de latence moyenne et `-24.6%` de tokens de sortie.
3. **Contrats d'erreur exploitables** : codes de retour distincts (`2..5`) et erreurs JSON structurées sur `stderr`.

### Limites observées
1. **Surcoût `--help` en entrée (+21.5% input tokens)** : lorsque l'agent ne dispose pas encore du `SKILL.md` dans son contexte système, il exécute `--help` à la volée. Sur des endpoints GET triviaux (`/health`), `curl` reste plus léger.
2. **Périmètre lecture seule dans ce POC** : les mutations et flux WebSocket ne sont pas couverts.

### Décision : **GO (ciblé)**

Le pattern `HKUDS/CLI-Anything` est validé pour les APIs internes dépourvues de serveur MCP dédié, en particulier dès qu'il y a des paramètres de filtrage, de l'authentification ou des chemins hiérarchiques.

### Prochaines étapes recommandées
1. **`JZacharie/helmscharts` (`opencode`)** : intégrer `cli-anything-kusanagi` (installation `pip install --no-deps` ou montage ConfigMap) et précharger son `SKILL.md` dans `~/.config/opencode/skills/` pour supprimer le surcoût de découverte `--help`.
2. **Généralisation à Proxmox (`cli-anything-pve`)** : appliquer exactement le même squelette Python stdlib pour encapsuler l'authentification PVE (`PVEAPIToken`), les chemins `/nodes/{node}/qemu/{vmid}/...` et les paramètres complexes, où le gain face à `curl` sera encore plus marqué.
