# DBD Tracker Overlay

Overlay desktop local inspirado no Valorant Tracker, reescrito em **Rust + Tauri v2 + Preact** para consumo mínimo de RAM e CPU. Fica sobre o Dead by Daylight, abre com `Ctrl+Shift+F` e salva os dados localmente em SQLite com busca instantânea FTS5.

## Coleta autônoma e Sessão

1. Clique em **Fazer login BHVR** apenas na primeira vez.
2. Entre na sua conta na janela oficial `stats.deadbydaylight.com`.
3. O token é capturado automaticamente; quando o token expira, o app renova a sessão silenciosamente usando o WebView persistente sem precisar logar novamente.

Enquanto estiver rodando (inclusive hibernado na bandeja em ~15–25 MB de RAM), o coletor verifica `Statistics` e `Recent Match History` em segundo plano e salva novas partidas no SQLite.

## Recursos principais

- **Busca FTS5 instantânea & Command Palette (`Ctrl+K`):** busca tolerante a acentos em mapas, killers, personagens, perks, add-ons, notas e tags, com paginação no banco e filtros combináveis.
- **Análises & Gráficos:** sessão recente (24h) com streaks, evolução temporal (dia/semana/mês), heatmap de atividade (dia × hora), distribuição de abates (`0K`–`4K` + `2v8`), performance de builds (combos de perks) e matchups (`Killer × Mapa`, `Survivor × Killer`).
- **Enciclopédia Wiki (PT-BR / EN):** perks, add-ons (com cores de raridade e identificação do Killer), itens e oferendas com cache local no SQLite.
- **Dados & Manutenção:** backup manual, exportação CSV/JSON, notas/tags por partida e compactação `zstd` do SQLite.

## Rodar em desenvolvimento

Requer Rust, Node.js 22+ e as dependências de sistema do Tauri v2 (`webkit2gtk-4.1`, `gtk+-3.0`, `libayatana-appindicator3`).

```bash
npm --prefix app/frontend install
npm --prefix app/frontend run build
cargo run --manifest-path app/Cargo.toml -p dbd-tracker-tauri
```

O banco local `dbd_tracker.sqlite3` fica em `~/.config/dbd-tracker-overlay/` (Linux) ou `%APPDATA%\dbd-tracker-overlay\` (Windows).

## Gerar AppImage / Executável

```bash
cd app/src-tauri
NO_STRIP=true ../frontend/node_modules/.bin/tauri build --bundles appimage
```

## Versionamento e Releases Automáticos

O workflow [release.yml](.github/workflows/release.yml) lê a versão de `app/src-tauri/tauri.conf.json`. Ao dar push na branch `main` com uma nova versão (ex: `2.0.0`), o GitHub Actions cria automaticamente a tag `v2.0.0`, compila os binários Linux (AppImage) e Windows (NSIS/EXE) e publica a Release no GitHub.
