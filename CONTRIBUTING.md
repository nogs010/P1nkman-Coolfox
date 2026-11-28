# Contribuindo com o P1nkman-Coolfox

Obrigado pelo interesse em contribuir! Este fork do **P1nkman / Victory** é focado em estabilidade, baixo consumo de RAM/VRAM e desempenho em PCs intermediários (ex.: CPU 6 núcleos, GPU 8–12 GB VRAM, 16 GB RAM, com ou sem Resizable BAR).

## Principais otimizações já incluídas nesta branch (`meu-pc-v2`)
- **CPU / Descritores:** `TlsViewsCache` lock-free + `ENTRY_GENS` atômico em `descriptor.rs` e pool best-fit.
- **Stutter / Memória:** `let_go_idle` limitado, fila de texturas intercalada, histerese para 16 GB de RAM e `VICTORY_CARD_BUFFERS_MB=1536`.
- **Visual e GPU:** portas de correções do `VIctory-NVIDIA` (`VICTORY_AMBIENT_SPECULAR`, `VICTORY_AMBIENT_ONCE`, `VICTORY_LEAVE_OUT`, `VICTORY_WATER_LIGHT=0`, correção de tearing e divisão por zero em shaders).
- **Scripts prontos:** `iniciar-p1nkman.cmd`, `iniciar-p1nkman-RT.cmd` e `aquecer-p1nkman.cmd`.

## Como compilar e rodar
1. Instale o [Rust](https://rustup.rs/) (a toolchain exata está em `rust-toolchain.toml`).
2. Copie `victory.example.toml` para `victory.toml` e configure o caminho do seu jogo (este arquivo é ignorado pelo `.gitignore`).
3. *(Opcional — FSR 3 Frame Generation)* Coloque as DLLs oficiais do **AMD FidelityFX SDK 2.4** em `fidelityfx/` (pasta ignorada pelo `.gitignore`).
4. Compile em modo release:
   ```powershell
   cargo build --release --locked -p victory
   ```
   *(Para CPU Zen 3 / otimização local: `$env:RUSTFLAGS="-C target-cpu=native"; cargo build --release --locked -p victory`)*
5. Defina `VICTORY_GAME_DIR` apontando para a pasta do jogo e execute `iniciar-p1nkman.cmd` (ou `aquecer-p1nkman.cmd` na primeira vez para pré-compilar shaders).

## Regras para Pull Requests e Issues
- **Nunca faça commit de arquivos do jogo, DLLs, binários, saves ou `victory.toml`.**
- Rode a verificação de política antes de abrir um PR:
  ```powershell
  cargo xtask policy
  ```
- Mantenha os PRs focados em uma melhoria/correção por vez.
- Ao relatar bugs ou quedas de FPS, informe seu hardware (CPU, GPU, RAM, ReBAR on/off) e anexe o log gerado em `%LOCALAPPDATA%\P1nkman-Coolfox\logs\`.

## Licença
Este projeto segue a licença **GPL-3.0-or-later** (veja `LICENSE`).
