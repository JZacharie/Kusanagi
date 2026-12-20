# Compatibilité Rust — `crates.io` API v1 (2027-02-01) & `rustup 1.29.4`

Date d'audit : `2026-12-20`
Issue : `JZacharie/Kusanagi#232`

## 1. Synthèse

| Sujet | Statut Kusanagi | Action requise |
| --- | --- | --- |
| **`crates.io` API v1** (breaking change `2027-02-01`) | **Non impacté** | Aucune migration d'API nécessaire ; garde-fou automatisé ajouté (`scripts/check-rust-compat.sh`). |
| **`rustup 1.29.4`** (publié le `2026-12-17`) | **Compatible** | Mettre à jour `rustup` sur les postes et runners auto-hébergés (`rustup self update`). |

## 2. Audit `crates.io` API v1 (échéance `2027-02-01`)

Référence : <https://blog.rust-lang.org/2026/12/18/crates-io-api-crate-versions/>

Rappel du changement :
- `GET /api/v1/crates/{name}` ne retourne plus `versions`, `keywords` ni `categories` par défaut (valeurs `null`). `?include=versions` et `?include=full` renverront `400 Bad Request`.
- `GET /api/v1/crates/{name}/versions` est toujours paginé (10 versions par défaut sans `per_page`, max 100 via `per_page=100` + `meta.next_page`).
- Cargo lui-même **n'est pas impacté** car il utilise le *sparse index* (`https://index.crates.io`).

Périmètre audité dans `JZacharie/Kusanagi` :
- `src/`, `tests/`, `scripts/`, `cli-anything-kusanagi/` : **0 appel** à `crates.io/api/v1/crates/...`.
- `.github/workflows/`, `.gitlab-ci.yml`, `Makefile`, `Dockerfile` : **0 appel** à `crates.io/api/v1/crates/...`.
- `Cargo.toml` et `Cargo.lock` : **0 crate client REST crates.io** (`crates_io_api`, `tame-index`, `crates-index`, `cargo-outdated`, `cargo-deny`, `cargo-metadata`).
- `Cargo.lock` référence uniquement l'index standard (`registry+https://github.com/rust-lang/crates.io-index`).
- `cargo-audit` (CI `.github/workflows/build.yml` via `taiki-e/install-action@cargo-audit`) interroge la base d'avis RustSec, pas `/api/v1/crates/{name}`.

## 3. Audit `rustup 1.29.4`

Référence : <https://blog.rust-lang.org/2026/12/17/Rustup-1.29.4/>

Changements notables dans `rustup 1.29.4` :
- Mise à jour de `rustls` et OpenSSL pour privilégier les algorithmes d'échange de clés post-quantiques lors des négociations TLS.
- Auto-installation MSVC par défaut sous Windows : Visual Studio 2026 et support des hôtes ARM64.

Inventaire des versions Rust/CI dans le dépôt :
- `rust-toolchain.toml` : `channel = "1.95"` (épingle le compilateur `rustc`, pas la version de `rustup`).
- `.github/workflows/build.yml` : runners hébergés GitHub `ubuntu-24.04` + `dtolnay/rust-toolchain@master` (`toolchain: 1.95`).
- `Dockerfile` : `lukemathwalker/cargo-chef:latest-rust-1.95-slim`.
- `.gitlab-ci.yml` : `image: rust:1.100-slim` *(dérive mineure constatée par rapport à `1.95`, hors périmètre de cette issue — à harmoniser séparément si nécessaire)*.
- Environnement de build `agent-ishikawa` : mis à niveau de `rustup 1.29.3` vers `1.29.4` (`rustup self update`).

## 4. Vérification automatisée

Exécuter localement ou en CI :

```bash
./scripts/check-rust-compat.sh
# Mode strict (échoue si rustup < 1.29.4) :
./scripts/check-rust-compat.sh --strict-rustup
```

Test automatisé associé : `tests/test_rust_compat.py` (vérifie l'absence d'appels `/api/v1/crates` et de crates clientes REST crates.io, ainsi que la présence de ce rapport).
