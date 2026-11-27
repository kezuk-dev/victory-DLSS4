@echo off
rem victory-7600: double-clic pour jouer (i5-13600KF, Radeon RX 7600 8 Go). ASCII seulement.
rem   Jouer.cmd          menu
rem   Jouer.cmd 1..4     lance ce mode directement
rem   Jouer.cmd check    montre ce qui est pret
setlocal
set "PS1=%~dp0scripts\play-fusion.ps1"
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
echo   GTA VI - victory-7600 (Radeon RX 7600 8 Go, Core i5-13600KF)
echo ==================================================================
echo   1. Series S, 720p agrandi par le jeu en 1080p          [recommande, le plus rapide]
echo   2. Series X 1920x1080, FSR du jeu Qualite (720p)       plus detaille
echo   3. Series X 1920x1080, FSR du jeu Performance (540p)   plus de marge, plus doux
echo   4. Series X 1920x1080 natif, sans agrandissement       le plus net, le plus lent
echo.
echo   Generation d'images : AMD Fluid Motion Frames dans AMD Software (LISEZMOI-7600.md)
echo.
echo   W. Refaire shaders et pipelines (apres une mise a jour du pilote AMD)
echo   R. Effacer les reglages enregistres par le menu F1
echo   C. Verifier ce qui est pret
echo   Q. Quitter
echo.
choice /c 1234WRCQ /n /m "Choix (1-4, W, R, C ou Q) : "
if errorlevel 8 goto :end
if errorlevel 7 (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Check
  echo.
  goto :menu
)
if errorlevel 6 (
  if exist "%~dp0victory-settings.txt" (
    del "%~dp0victory-settings.txt"
    echo Reglages du menu F1 effaces.
  ) else (
    echo Aucun reglage du menu F1 enregistre.
  )
  echo.
  goto :menu
)
if errorlevel 5 (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Shaders -Pipelines -NoBackup
  echo.
  goto :menu
)
if errorlevel 4 (set "PICK=4") else if errorlevel 3 (set "PICK=3") else if errorlevel 2 (set "PICK=2") else (set "PICK=1")

:run
echo.
powershell -NoProfile -ExecutionPolicy Bypass -File "%PS1%" -Mode %PICK%

:end
echo.
pause
