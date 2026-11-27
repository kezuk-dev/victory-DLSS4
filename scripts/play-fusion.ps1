# VIctory-Fusion : lance le jeu avec les réglages de ce PC (Ryzen 7 5700X3D, RTX 4060 Ti 8 Go, 32 Go de RAM,
# écran 1920x1080). Jouer.cmd l'appelle. Dans l'ordre :
#   1. trouve le jeu (game_dir de victory.toml)
#   2. sauvegarde les parties (%LOCALAPPDATA%\victory\data\7952987A), copie vérifiée fichier par fichier
#   3. propose une fois de récupérer les fichiers DLSS de NVIDIA (environ 70 Mo, depuis le GitHub de NVIDIA)
#   4. traduit les shaders du jeu à l'avance après chaque nouvelle compilation, et fait les pipelines que les
#      parties d'avant ont utilisées (moins de saccades)
#   5. lance scripts\play-foxhound.ps1 avec le mode choisi ; pc-settings.txt ajoute les réglages de ce PC
#
# Modes (mesurés sur ce PC le 2026-11-27, dans le monde ; images affichées par seconde) :
#         1 Series S, DLSS Qualité + génération d'images 2x       42 (au moins 38 à l'arrêt, 36 au 5e centile en marche)
#         2 Series S, DLSS Performance + génération d'images 2x   44 (au moins 42 à l'arrêt, 36 au 5e centile en marche)
#         3 Series S, DLSS Performance, sans génération            23, la latence la plus faible
#         4 Series X en 1920x1080 natif, DLSS Performance + génération d'images 2x (non mesuré ainsi)
param(
    [ValidateSet('1', '2', '3', '4', '5')][string]$Mode = '1',
    [switch]$Check,
    [switch]$Shaders,
    [switch]$NoBackup
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$victory = Join-Path $repo 'target\release\victory.exe'
$sl = Join-Path $repo 'nvidia-sdk\Streamline\bin\x64'

function Get-GameDir {
    $toml = Join-Path $repo 'victory.toml'
    if (Test-Path $toml) {
        foreach ($line in Get-Content $toml -Encoding UTF8) {
            if ($line -match "^\s*game_dir\s*=\s*'([^']+)'") { return $Matches[1] }
            if ($line -match '^\s*game_dir\s*=\s*"([^"]+)"') { return $Matches[1] }
        }
    }
    if ($env:VICTORY_GAME_DIR) { return $env:VICTORY_GAME_DIR }
    return $null
}

$gameDir = Get-GameDir
$gameExe = if ($gameDir) { Join-Path $gameDir 'game_scarlett_master.exe' } else { $null }
if (-not $gameExe -or -not (Test-Path -LiteralPath $gameExe)) {
    Write-Host "Jeu introuvable. Indique le dossier qui contient game_scarlett_master.exe dans victory.toml :"
    Write-Host "  [paths]"
    Write-Host "  game_dir = 'C:\chemin\vers\le\jeu'"
    exit 1
}

switch ($Mode) {
    '1' { $opts = @{ SeriesS = $true; Dlss = 'quality'; FrameGen = $true }; $what = 'Series S, DLSS Qualité + génération d''images 2x (net et fluide)' }
    '2' { $opts = @{ SeriesS = $true; Dlss = 'performance'; FrameGen = $true }; $what = 'Series S, DLSS Performance + génération d''images 2x (le plus de marge)' }
    # Sans génération d'images, la carte a de la marge et le thread de soumission limite : le tas de constantes
    # lu en place et les fenêtres dans la Resizable BAR le soulagent (19,6 -> 23,2 fps mesurés).
    '3' { $opts = @{ SeriesS = $true; Dlss = 'performance'; NoFrameGenReady = $true; Base = @{ VICTORY_PORT_CONSTANTS = '1'; VICTORY_WINDOWS_BAR_MB = '512' } }; $what = 'Series S, DLSS Performance, sans génération d''images (le plus réactif)' }
    '4' { $opts = @{ Res = '1080'; Dlss = 'performance'; FrameGen = $true }; $what = 'Series X en 1920x1080 natif, DLSS Performance + génération d''images 2x (plus détaillé)' }
    '5' { $opts = @{ Res = '1080'; Dlss = 'quality'; FrameGen = $true }; $what = 'Series X en 1920x1080 natif, DLSS Qualité + génération d''images 2x' }
}

# L'état du PC pour la génération d'images et la mémoire.
$hags = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -Name HwSchMode -ErrorAction SilentlyContinue).HwSchMode
$hagsOff = ($hags -eq 1) -or ($null -eq $hags -and [Environment]::OSVersion.Version.Build -lt 22000)
$os = Get-CimInstance Win32_OperatingSystem
$commitGB = [math]::Round($os.TotalVirtualMemorySize / 1MB, 1)
$ramGB = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)

if ($Check) {
    Write-Host "dépôt    : $repo"
    Write-Host "jeu      : $gameExe"
    Write-Host "mode     : $Mode ($what)"
    Write-Host "compilé  : $(if (Test-Path $victory) { (Get-Item $victory).LastWriteTime } else { 'non (compilé au premier lancement)' })"
    Write-Host "DLSS     : $(if (Test-Path (Join-Path $sl 'sl.interposer.dll')) { 'présent' } else { 'absent (proposé au lancement)' })"
    Write-Host "HAGS     : $(if ($hagsOff) { 'désactivé : la génération d''images ne marchera pas' } else { 'activé' })"
    Write-Host "mémoire  : $ramGB Go de RAM, $commitGB Go de mémoire validable (RAM + fichier d'échange)"
    # Le cache de shaders du pilote NVIDIA, plafonné par application : un fichier plein n'en garde plus.
    $full = @(Get-ChildItem "$env:LOCALAPPDATA\NVIDIA\DXCache" -File -ErrorAction SilentlyContinue | Where-Object { $_.Length -ge 2GB })
    if ($full.Count) {
        Write-Host "cache    : un fichier du cache de shaders NVIDIA est à 2 Go ($($full[0].Name)) : s'il est celui de la"
        Write-Host '           couche, des pipelines se recompilent à chaque partie. Panneau de configuration NVIDIA >'
        Write-Host '           Gérer les paramètres 3D > Taille du cache de shaders : Illimitée.'
    }
    exit 0
}
if (Get-Process victory -ErrorAction SilentlyContinue) { Write-Host 'Le jeu tourne déjà. Ferme-le d''abord.'; exit 1 }

# 2. Sauvegarde des parties, vérifiée fichier par fichier ; les 5 plus récentes sont gardées.
if (-not $NoBackup) {
    $src = Join-Path $env:LOCALAPPDATA 'victory\data\7952987A'
    if (Test-Path $src) {
        $root = Join-Path $env:USERPROFILE 'victory-save-backups'
        $dst = Join-Path $root ('7952987A-{0:yyyyMMdd-HHmmss}' -f (Get-Date))
        New-Item -ItemType Directory -Force $root | Out-Null
        Copy-Item $src $dst -Recurse -Force
        $files = @(Get-ChildItem $src -Recurse -File)
        $bad = 0
        foreach ($f in $files) {
            $t = Join-Path $dst $f.FullName.Substring($src.Length)
            try { if (-not (Test-Path $t) -or (Get-FileHash $f.FullName).Hash -ne (Get-FileHash $t).Hash) { $bad++ } } catch { $bad++ }
        }
        if ($bad) { Write-Host "La vérification de la sauvegarde a échoué ($bad fichiers sur $($files.Count)). Lancement annulé."; exit 1 }
        Write-Host "Parties sauvegardées : $dst ($($files.Count) fichiers)"
        Get-ChildItem $root -Directory -Filter '7952987A-*' | Sort-Object Name -Descending | Select-Object -Skip 5 |
            ForEach-Object { Remove-Item $_.FullName -Recurse -Force }
    }
}

# 3. Les fichiers DLSS et génération d'images de NVIDIA : demandés une fois.
if (-not (Test-Path (Join-Path $sl 'sl.interposer.dll'))) {
    Write-Host ''
    Write-Host 'Les fichiers DLSS et génération d''images de NVIDIA ne sont pas là (environ 70 Mo,'
    Write-Host 'téléchargés depuis github.com/NVIDIA-RTX/Streamline, sous la licence de NVIDIA).'
    $answer = Read-Host 'Les télécharger maintenant ? (O/N)'
    if ($answer -match '^[oOyY]') {
        try { & (Join-Path $PSScriptRoot 'get-nvidia-sdks.ps1') }
        catch { Write-Host "Échec ($($_.Exception.Message)) : le jeu tourne sans DLSS ni génération d'images." }
    } else {
        Write-Host 'Sans eux, le jeu utilise sa propre mise à l''échelle, sans génération d''images.'
    }
}
if ($opts.FrameGen -and $hagsOff) {
    Write-Host 'La planification GPU à accélération matérielle est désactivée : la génération d''images ne'
    Write-Host 'marchera pas (Paramètres > Système > Écran > Graphiques > Paramètres par défaut).'
}
if ($commitGB -lt 48) {
    Write-Host ''
    Write-Host "Mémoire validable : $commitGB Go (RAM + fichier d'échange). Le jeu peut en demander plus de 30 :"
    Write-Host "s'il se ferme seul (erreur 1455), mets un fichier d'échange fixe de 32 Go sur C:"
    Write-Host "(Paramètres > Système > Informations système > Paramètres avancés > Performances > Avancé)."
}

# La compilation, la première fois (ou si target\release\victory.exe a été effacé).
if (-not (Test-Path $victory)) {
    Write-Host 'Première fois : compilation de la couche (quelques minutes) ...'
    Push-Location $repo
    try { cargo build --release --locked -p victory } finally { Pop-Location }
    if (-not (Test-Path $victory)) { Write-Host "La compilation n'a pas produit $victory."; exit 1 }
}

# 4. Les shaders du jeu traduits à l'avance, une fois par compilation (sinon des objets manquent et l'image
# saccade le temps que chacun soit traduit en jouant).
$mark = Join-Path $env:LOCALAPPDATA 'victory\fusion-shaders.txt'
$stamp = [string](Get-Item $victory).LastWriteTimeUtc.Ticks
$done = if (Test-Path $mark) { (Get-Content $mark -TotalCount 1) } else { '' }
if ($Shaders -or $done -ne $stamp) {
    Write-Host 'Traduction des shaders du jeu à l''avance (quelques minutes, une fois par compilation) ...'
    $env:VICTORY_HOST_WAVE = '32'   # NVIDIA : vagues de 32
    Push-Location $repo
    try { & $victory shaders; if ($LASTEXITCODE -eq 0) { Set-Content -Path $mark -Value $stamp -Encoding ASCII } }
    finally { Pop-Location; Remove-Item Env:VICTORY_HOST_WAVE -ErrorAction SilentlyContinue }
}
# Les pipelines que les parties d'avant ont dessinées et que le pilote n'a pas encore faites (environ une
# seconde quand il n'y en a pas ; quelques minutes après une mise à jour du pilote ou de la couche).
Write-Host 'Pipelines des parties précédentes ...'
$env:VICTORY_HOST_WAVE = '32'
$env:VICTORY_LOG = 'warn'
Push-Location $repo
try { & $victory warm --used 2>$null | Select-Object -Last 1 }
finally { Pop-Location; Remove-Item Env:VICTORY_HOST_WAVE, Env:VICTORY_LOG -ErrorAction SilentlyContinue }
if ($Shaders) { exit 0 }

# 5. Lancement.
Write-Host ''
Write-Host "Lancement : $what"
Write-Host 'En jeu : F1 menu des réglages, F3 statistiques. Garde cette fenêtre ouverte pendant la partie.'
Write-Host 'Les choix enregistrés dans le menu F1 passent avant ce mode (option R de Jouer.cmd pour les effacer).'
$ErrorActionPreference = 'Continue'
& (Join-Path $PSScriptRoot 'play-foxhound.ps1') -Exe $gameExe -Build release @opts
