@echo off
setlocal EnableExtensions DisableDelayedExpansion
rem Pre-compila os pipelines usados pelo jogo (cache-v3) com 6 processos. Feche o jogo antes.
rem Rode uma vez apos cada atualizacao do victory.exe ou do driver NVIDIA.
if not defined VICTORY_GAME_DIR set "VICTORY_GAME_DIR=C:\Users\paulo\Downloads\GTA6.Xbox.v1.0.2.1-CYBERLEEK"
set "VICTORY_DATA_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\data"
set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\P1nkman-Coolfox\cache-v3"
set "VICTORY_SCALAR_SPLITS=0"
set "VICTORY_LIBRARY=1"
if not exist "%VICTORY_CACHE_DIR%" mkdir "%VICTORY_CACHE_DIR%"
if not exist "%~dp0target\release\victory.exe" (echo Compile o programa primeiro. & pause & exit /b 1)
tasklist /FI "IMAGENAME eq victory.exe" 2>nul | find /I "victory.exe" >nul && (echo Feche o jogo e outros victory.exe antes de aquecer. & pause & exit /b 1)
echo ============================================================================
echo  Aquecendo shaders do P1nkman-Coolfox (6 processos). Pode levar alguns minutos.
echo ============================================================================
"%~dp0target\release\victory.exe" warm --used --jobs 6
pause
