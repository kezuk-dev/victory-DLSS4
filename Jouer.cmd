@echo off
rem VIctory-Fusion: double-clic pour jouer, avec les reglages de ce PC. ASCII seulement.
rem   Jouer.cmd          menu
rem   Jouer.cmd 1..5     lance ce mode directement
rem   Jouer.cmd check    montre ce qui est pret
setlocal
rem Le dossier de ce fichier ; copie ailleurs, celui que le lanceur Vyron a note (depot= de lanceur.txt).
set "PS1=%~dp0scripts\play-fusion.ps1"
if not exist "%PS1%" if exist "%LOCALAPPDATA%\victory\lanceur.txt" for /f "usebackq tokens=1* delims==" %%a in ("%LOCALAPPDATA%\victory\lanceur.txt") do if /i "%%a"=="depot" set "PS1=%%b\scripts\play-fusion.ps1"
if not exist "%PS1%" (
  echo Introuvable : %PS1%
  pause
  exit /b 1
)
if /i "%~1"=="check" (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Check
  pause
  exit /b 0
)
set "PICK=%~1"
if not "%PICK%"=="" goto :run

:menu
echo ==================================================================
echo   Vyron - victory-DLSS4 (RTX 4060 Ti 8 Go, Ryzen 7 5700X3D)
echo ==================================================================
echo   1. Series S + DLSS Performance, sans generation d'images  ~26 fps, textures completes [conseille]
echo   2. Series S + DLSS Qualite, sans generation d'images      ~25 fps, un peu plus net
echo   3. Series S + DLSS Qualite + generation d'images 2x      ~40 im/s affichees, moins de textures
echo   4. Series X 1920x1080 natif + DLSS Perf. + generation 2x  plus detaille
echo   5. Series X 1920x1080 natif + DLSS Qualite + generation 2x
echo.
echo   W. Refaire shaders et pipelines (apres une mise a jour du pilote)
echo   R. Effacer les reglages enregistres par le menu F1
echo   C. Verifier ce qui est pret
echo   Q. Quitter
echo.
choice /c 12345WRCQ /n /m "Choix (1-5, W, R, C ou Q) : "
if errorlevel 9 goto :end
if errorlevel 8 (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Check
  echo.
  goto :menu
)
if errorlevel 7 (
  if exist "%~dp0victory-settings.txt" (
    del "%~dp0victory-settings.txt"
    echo Reglages du menu F1 effaces.
  ) else (
    echo Aucun reglage du menu F1 enregistre.
  )
  echo.
  goto :menu
)
if errorlevel 6 (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Shaders -NoBackup
  echo.
  goto :menu
)
if errorlevel 5 (set "PICK=5") else if errorlevel 4 (set "PICK=4") else if errorlevel 3 (set "PICK=3") else if errorlevel 2 (set "PICK=2") else (set "PICK=1")

:run
echo.
powershell -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Mode %PICK%

:end
echo.
pause
