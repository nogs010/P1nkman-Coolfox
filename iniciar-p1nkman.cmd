@echo off
setlocal EnableExtensions DisableDelayedExpansion
rem Perfil P1nkman-Coolfox - Otimizado para PCs intermediarios (ex.: 6c/12t + 12GB VRAM + 16GB RAM)
rem Defina VICTORY_GAME_DIR no ambiente ou edite a linha abaixo com o caminho da sua pasta do jogo:
if not defined VICTORY_GAME_DIR (
  echo Defina VICTORY_GAME_DIR apontando para a pasta do jogo ^(onde esta game_scarlett_master.exe^).
  echo Exemplo: set "VICTORY_GAME_DIR=C:\Games\GTA6"
  pause
  exit /b 1
)
set "VICTORY_DATA_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\data"
set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\cache-v3"

rem === Fase 2: Meta 20-30 FPS (sem RT primeiro; para Fase 3 troque VICTORY_BVH_BUILDER=1, VICTORY_PORT_RT=1 e VICTORY_RT_MISS=0) ===
set "VICTORY_BVH_BUILDER="
set "VICTORY_PORT_RT=0"
set "VICTORY_RT_MISS=1"
set "VICTORY_AMBIENT=0.8"
set "VICTORY_AMBIENT_SPECULAR=1"
set "VICTORY_AMBIENT_ONCE=1"
set "VICTORY_AMBIENT_AIR=1.5"
set "VICTORY_AMBIENT_SETTLE=250,3"
rem VIctory-NVIDIA: pula desfragmentacao de decals (-5.6 ms GPU) + heat-haze borrado + luz de agua quebrada em wave32 (-15 ms GPU)
set "VICTORY_LEAVE_OUT=02384a60fda6f2d0,731a39171b568298"
set "VICTORY_WATER_LIGHT=0"

rem === Upscaler FidelityFX (FSR 3.1.x) + Frame Generation 2x (F4 liga/desliga; requer DLLs oficiais AMD FidelityFX SDK 2.4 em fidelityfx\) ===
set "VICTORY_FRAME_INTERVAL_MS=12.5"
set "VICTORY_UPSCALER=7"
set "VICTORY_OUTPUT=1920x1080"
set "VICTORY_FSR_FRAMEGEN=1"
set "VICTORY_FG_FENCE_WAIT=1"
set "VICTORY_FIDELITYFX_DIR=%~dp0fidelityfx"

rem === Guardrails Onda 1+2+3 para 16 GB RAM + 12 GB VRAM (RTX 3060) em modo Xbox Series S ===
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
set "VICTORY_CARD_BUFFERS_MB=1536"
set "VICTORY_CARD_BUFFERS_MIN_KB=64"
set "VICTORY_CARD_ROOM_FOR_TARGETS_MB=1600"
set "VICTORY_CARD_TOUCHED=1"
set "VICTORY_CARD_COMPARE_EVERY=120"
set "VICTORY_ASK_EARLY=0"
set "VICTORY_PIPELINE_WORKERS=3"
set "VICTORY_TEXTURE_LOOK_MS=350"
set "VICTORY_KEEP_SHOWN=2"
set "VICTORY_PLACED_ORDER=1"
set "VICTORY_FETCH_CHECK=1"

rem === Base de performance avatarmanz + Renderer Ports 1, 2, 6 e 7 + Concorrencia CPU Fase 1 ===
set "VICTORY_TEXTURE_NO_WAIT=1"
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
set "VICTORY_THIN=1"
set "VICTORY_THIN_THREADS=4"
set "VICTORY_LAND_THREADS=3"
set "VICTORY_LAND_SKIP=1"
set "VICTORY_SUBMIT_FRAMES=2"
set "VICTORY_ASYNC_SUBMIT=1"
set "VICTORY_JOIN_PARTS=8"
set "VICTORY_UPLOAD_AHEAD=1"

rem Port 1 desligado sem Resizable BAR (na RTX 3060 sem ReBAR, Port 1=0 cortou o tempo de GPU pela metade: 109 -> 56 ms!)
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
set "P1_LOG=%P1_LOG_DIR%\p1nkman-%STAMP%.log"
echo P1nkman meu-pc-v2 (Series S + Ports 1/2/6/7 + guardrails RTX 3060 12GB / 16GB RAM). Log: %P1_LOG%
pushd "%~dp0"
"%~dp0target\release\victory.exe" run --console series-s "%VICTORY_GAME_DIR%\game_scarlett_master.exe" --execute > "%P1_LOG%" 2>&1
set "P1_CODE=%ERRORLEVEL%"
popd
echo Encerrado com codigo %P1_CODE%. Log: %P1_LOG%
pause
exit /b %P1_CODE%
