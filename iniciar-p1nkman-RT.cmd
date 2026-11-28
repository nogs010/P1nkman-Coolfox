@echo off
setlocal EnableExtensions DisableDelayedExpansion
rem Perfil P1nkman-Coolfox COM RAY TRACING - Otimizado para 12GB VRAM + 16GB RAM
if not defined VICTORY_GAME_DIR (
  echo Defina VICTORY_GAME_DIR apontando para a pasta do jogo ^(onde esta game_scarlett_master.exe^).
  echo Exemplo: set "VICTORY_GAME_DIR=C:\Games\GTA6"
  pause
  exit /b 1
)
set "VICTORY_DATA_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\data"
set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\cache-v3"

rem === Fase 3: Ray Tracing ON (RTGI + Reflexos RT na agua e interiores) ===
set "VICTORY_BVH_BUILDER=1"
set "VICTORY_PORT_RT=1"
set "VICTORY_RT_MISS=0"
set "VICTORY_LOW_EARLY_MB=1536"

rem === Upscaler FidelityFX (FSR 3.1.x) + Frame Generation 2x (F4 liga/desliga) ===
set "VICTORY_FRAME_INTERVAL_MS=12.5"
set "VICTORY_UPSCALER=7"
set "VICTORY_OUTPUT=1920x1080"
set "VICTORY_FSR_FRAMEGEN=1"
set "VICTORY_FG_FENCE_WAIT=1"
set "VICTORY_FIDELITYFX_DIR=%~dp0fidelityfx"

rem === Guardrails Onda 1+2+3 para 16 GB RAM + 12 GB VRAM (RTX 3060) com prioridade para texturas ===
set "VICTORY_RESIDENCY=1"
set "VICTORY_RESIDENCY_LIMITED=1"
set "VICTORY_WAIT_RESIDENT=textures"
set "VICTORY_LEVELS_ON_DEMAND=0"
set "VICTORY_TEXTURE_MAX=2048"
set "VICTORY_TEXTURE_KEEP_PERCENT=72"
set "VICTORY_WC_NO_BACK=1"
set "VICTORY_FILE_PHYSICAL=auto"
set "VICTORY_WINDOWS_BAR_MB=0"
set "VICTORY_WINDOW_BUDGET_MB=384"
set "VICTORY_CARD_WINDOWS_MB=768"
set "VICTORY_CARD_BUFFERS_MB=1024"
set "VICTORY_CARD_BUFFERS_MIN_KB=64"
set "VICTORY_CARD_ROOM_FOR_TARGETS_MB=1600"
set "VICTORY_CARD_TOUCHED=1"
set "VICTORY_CARD_COMPARE_EVERY=60"
set "VICTORY_ASK_EARLY=1"
set "VICTORY_PIPELINE_WORKERS=3"

rem === Base de performance avatarmanz + Renderer Ports 1, 2, 6 e 7 (Port 5 CBV desligado: NVIDIA 1M heap) ===
set "VICTORY_TEXTURE_NO_WAIT=0"
set "VICTORY_RELAY=2"
set "VICTORY_WIDE_BACK=1"
set "VICTORY_CARD_REHASH_RUNS=1"
set "VICTORY_JOIN_COPIES=1"
set "VICTORY_INDIRECT_WINDOW=1"
set "VICTORY_RELAY_COPY=1"
set "VICTORY_CARD_STEPS=2"
set "VICTORY_INDIRECT_BATCH=2"
set "VICTORY_MAP_THREADS=1"
set "VICTORY_TITLE_PRIORITIES=0"
set "VICTORY_CARD_AWAKE=0"
set "VICTORY_SHOW_AFTER=1"
set "VICTORY_THIN=0"
set "VICTORY_ASYNC_SUBMIT=1"
set "VICTORY_JOIN_PARTS=8"
set "VICTORY_UPLOAD_AHEAD=1"

rem Port 1 desligado sem Resizable BAR (na RTX 3060 sem ReBAR, Port 1=0 cortou o tempo de GPU pela metade)
set "VICTORY_PORT_CONSTANTS=0"
set "VICTORY_PORT_DESCRIPTORS=1"
set "VICTORY_PORT_GUARD=1"
set "VICTORY_PORT_JOURNAL=1"
set "VICTORY_INPLACE_PROBE=0"
set "VICTORY_D3D12_BACKGROUND=0"
set "VICTORY_FILL_TITLE=2"
set "VICTORY_GUARD_HOT=150"

rem === HUD e Log ===
set "VICTORY_PANEL=1"
set "VICTORY_LOG=warn,victory_gpu::host=info,victory_gpu::framegen=info,victory_hle::modules::fidelityfx=info,victory_gpu::port=info,victory_gpu::inplace=info"

if not "%~1"=="" (echo Este iniciador nao aceita argumentos. & pause & exit /b 2)
if not exist "%VICTORY_GAME_DIR%\game_scarlett_master.exe" (echo Jogo nao encontrado. Edite VICTORY_GAME_DIR no iniciador. & pause & exit /b 1)
if not exist "%~dp0target\release\victory.exe" (echo Compile o programa primeiro. & pause & exit /b 1)
for /f %%t in ('powershell -NoProfile -Command "Get-Date -Format yyyyMMdd-HHmmss-fff"') do set "STAMP=%%t"
if not defined STAMP (echo Nao foi possivel gerar o nome do log. & pause & exit /b 1)
set "P1_LOG_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\logs"
if not exist "%P1_LOG_DIR%" mkdir "%P1_LOG_DIR%"
if not exist "%P1_LOG_DIR%" (echo Falha ao criar pasta de logs. & pause & exit /b 1)
if exist "%VICTORY_DATA_DIR%\7952987A\saves" (
  robocopy "%VICTORY_DATA_DIR%\7952987A\saves" "%LOCALAPPDATA%\P1nkman-Coolfox\backup-saves\%STAMP%" /E /NFL /NDL /NJH /NJS /NP >nul
  if errorlevel 8 (echo Falha no backup dos saves. & pause & exit /b 1)
)
set "P1_LOG=%P1_LOG_DIR%\p1nkman-rt-%STAMP%.log"
echo P1nkman meu-pc-v2 FASE 3 (RAY TRACING ON + 720p + FSR 3 FG 2x). Log: %P1_LOG%
pushd "%~dp0"
"%~dp0target\release\victory.exe" run --console series-s "%VICTORY_GAME_DIR%\game_scarlett_master.exe" --execute > "%P1_LOG%" 2>&1
set "P1_CODE=%ERRORLEVEL%"
popd
echo Encerrado com codigo %P1_CODE%. Log: %P1_LOG%
pause
exit /b %P1_CODE%
