@echo off
setlocal EnableExtensions DisableDelayedExpansion
rem Pre-compila os pipelines usados pelo jogo (cache-v3) com 6 processos. Feche o jogo antes.
rem Rode uma vez apos cada atualizacao do victory.exe ou do driver NVIDIA.
if not defined VICTORY_GAME_DIR (
  echo Defina VICTORY_GAME_DIR apontando para a pasta do jogo ^(onde esta game_scarlett_master.exe^).
  echo Exemplo: set "VICTORY_GAME_DIR=C:\Games\GTA6"
  pause
  exit /b 1
)
set "VICTORY_DATA_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\data"
set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\cache-v3"
rem Mesmo perfil do iniciar-p1nkman.cmd (a chave do cache depende destas variaveis)
set "VICTORY_BVH_BUILDER="
set "VICTORY_PORT_RT=0"
set "VICTORY_RT_MISS=1"
set "VICTORY_AMBIENT=0.75"
set "VICTORY_AMBIENT_AIR=1.5"
set "VICTORY_AMBIENT_SETTLE=250,3"
set "VICTORY_FRAME_INTERVAL_MS=12.5"
set "VICTORY_UPSCALER=7"
set "VICTORY_OUTPUT=1920x1080"
set "VICTORY_FSR_FRAMEGEN=1"
set "VICTORY_FG_FENCE_WAIT=1"
set "VICTORY_FIDELITYFX_DIR=%~dp0fidelityfx"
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
set "VICTORY_PORT_CONSTANTS=0"
set "VICTORY_PORT_DESCRIPTORS=1"
set "VICTORY_PORT_GUARD=1"
set "VICTORY_PORT_JOURNAL=1"
set "VICTORY_INPLACE_PROBE=0"
set "VICTORY_D3D12_BACKGROUND=0"
set "VICTORY_FILL_TITLE=2"
set "VICTORY_GUARD_HOT=150"
if not exist "%VICTORY_CACHE_DIR%" mkdir "%VICTORY_CACHE_DIR%"
if not exist "%~dp0target\release\victory.exe" (echo Compile o programa primeiro. & pause & exit /b 1)
tasklist /FI "IMAGENAME eq victory.exe" 2>nul | find /I "victory.exe" >nul && (echo Feche o jogo e outros victory.exe antes de aquecer. & pause & exit /b 1)
echo ============================================================================
echo  Aquecendo shaders do P1nkman-Coolfox (6 processos). Pode levar alguns minutos.
echo ============================================================================
"%~dp0target\release\victory.exe" warm --used --jobs 6
pause
