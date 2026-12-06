# cli-anything-kusanagi

POC wrapper CLI *agent-native* pour l'API **Kusanagi**, conçu selon le pattern [`HKUDS/CLI-Anything`](https://github.com/HKUDS/CLI-Anything) (issue #198).

## Caractéristiques

- **Zéro dépendance externe** (Python 3.10+ stdlib uniquement : `argparse`, `urllib.request`, `json`) — intégration triviale dans une image container minimale (`opencode`).
- **Sortie JSON déterministe** (`--json` utilisable avant ou après la sous-commande, clés triées, enveloppe `{"ok": true, "endpoint": ..., "status_code": ..., "data": ...}`).
- **Codes de retour explicites** (`0` OK, `2` arguments invalides, `3` erreur réseau/timeout, `4` erreur HTTP 4xx/5xx, `5` JSON invalide).
- **`--help` auto-descriptif** et `SKILL.md` embarqué pour les agents (`opencode-ai`, `antigravity`).

## Installation & Tests

```bash
pip install -e ./cli-anything-kusanagi
python3 -m unittest discover -s cli-anything-kusanagi/tests -v
```

## Utilisation rapide

```bash
export KUSANAGI_URL="http://kusanagi-dev.kusanagi-dev.svc.cluster.local"
cli-anything-kusanagi health check --json
cli-anything-kusanagi k8s pods --namespace kusanagi-dev --json
cli-anything-kusanagi cilium status --json
```
