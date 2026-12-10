# VIctory-Fusion : un essai mesuré. Lance le jeu avec des réglages donnés, passe les menus avec des touches
# programmées (VICTORY_KEYS), le laisse tourner -Seconds secondes, le ferme, puis résume les lignes de fréquence
# d'images du journal prises dans le monde (plus de -MinDraws dessins par image) pendant les -Measure dernières
# secondes. Le résultat est ajouté à %LOCALAPPDATA%\victory\bench.txt.
#
#   .\scripts\bench-fusion.ps1 -Name base -SeriesS -Dlss quality
#   .\scripts\bench-fusion.ps1 -Name fg -SeriesS -Dlss quality -FrameGen
#   .\scripts\bench-fusion.ps1 -Name x1080 -Res 1080 -More @{VICTORY_PORT_CONSTANTS='1'}
#
# Les parties sont sauvegardées avant (le jeu est fermé de force à la fin), et ce que le menu F1 a enregistré
# est mis de côté pendant l'essai.
param(
    [Parameter(Mandatory)][string]$Name,
    [switch]$SeriesS,
    [string]$Res = '1440',
    [string]$Dlss = 'quality',
    [switch]$FrameGen,
    [switch]$NoFrameGenReady,
    [int]$Fps = 1000,
    [hashtable]$More = @{},
    [int]$Seconds = 200,
    [int]$Measure = 60,
    [int]$MinDraws = 1500,
    [ValidateSet('release', 'diag', 'sysheap')][string]$Build = 'release',
    [string]$Keys = '20:Enter,26:Enter,32:Enter,38:Enter,44:Enter,50:Enter',
    # -Drive : Entrée toutes les 3 s tant que le jeu n'est pas dans le monde (écran titre, « select player »,
    # chargement), puis le même parcours depuis l'arrivée (marche, course, marche) et -InWorld secondes de mesure
    # comptées depuis l'arrivée. Les touches passent par VICTORY_KEYS_FILE ; -Keys n'est pas utilisé.
    [switch]$Drive,
    [int]$InWorld = 120,
    [int]$MaxMenu = 240
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$logs = Join-Path $env:LOCALAPPDATA 'victory\logs'
$results = Join-Path $env:LOCALAPPDATA 'victory\bench.txt'

$gameDir = $null
foreach ($line in Get-Content (Join-Path $repo 'victory.toml') -Encoding UTF8) {
    if ($line -match "^\s*game_dir\s*=\s*'([^']+)'") { $gameDir = $Matches[1] }
}
$gameExe = Join-Path $gameDir 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $gameExe)) { throw "jeu introuvable : $gameExe" }
if (Get-Process victory -ErrorAction SilentlyContinue) { throw 'le jeu tourne déjà' }

# Les parties, copiées et vérifiées.
$src = Join-Path $env:LOCALAPPDATA 'victory\data\7952987A'
if (Test-Path $src) {
    $dst = Join-Path $env:USERPROFILE ('victory-save-backups\7952987A-{0:yyyyMMdd-HHmmss}-bench' -f (Get-Date))
    Copy-Item $src $dst -Recurse -Force
    foreach ($f in Get-ChildItem $src -Recurse -File) {
        $t = Join-Path $dst $f.FullName.Substring($src.Length)
        if (-not (Test-Path $t) -or (Get-FileHash $f.FullName).Hash -ne (Get-FileHash $t).Hash) { throw "copie de $($f.Name) invalide" }
    }
}

# Ce que le menu F1 a enregistré passerait avant les réglages de l'essai : mis de côté.
$menuFile = Join-Path $repo 'victory-settings.txt'
$aside = "$menuFile.bench-aside"
if (Test-Path $menuFile) { Move-Item $menuFile $aside -Force }

$keysFile = Join-Path $env:TEMP "victory-bench-keys-$PID.txt"
if ($Drive) {
    Set-Content -Path $keysFile -Value '' -Encoding ASCII
    $extra = @{ VICTORY_KEYS_FILE = $keysFile; VICTORY_MOUSE_CAPTURE = '0' }
} else {
    $extra = @{ VICTORY_KEYS = $Keys; VICTORY_MOUSE_CAPTURE = '0' }
}
foreach ($k in $More.Keys) { $extra[$k] = $More[$k] }
$launchArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'play-foxhound.ps1'), '-Exe', $gameExe,
    '-Build', $Build, '-Res', $Res, '-Dlss', $Dlss, '-Fps', $Fps)
if ($SeriesS) { $launchArgs += '-SeriesS' }
if ($FrameGen) { $launchArgs += '-FrameGen' }
if ($NoFrameGenReady) { $launchArgs += '-NoFrameGenReady' }
# play-foxhound.ps1 lit -More comme une table : passée par un fichier de commande.
$launch = Join-Path $env:TEMP "victory-bench-$PID.ps1"
$moreText = ($extra.GetEnumerator() | ForEach-Object { "'$($_.Key)'='$($_.Value -replace "'", "''")'" }) -join '; '
$quoted = ($launchArgs[4..($launchArgs.Count - 1)] | ForEach-Object { if ($_ -match '^-') { $_ } else { "'$($_ -replace "'", "''")'" } }) -join ' '
Set-Content -Path $launch -Encoding UTF8 -Value "& $quoted -More @{ $moreText }"

$before = @(Get-ChildItem $logs -Filter 'foxhound-*.log' -ErrorAction SilentlyContinue | ForEach-Object FullName)
$began = Get-Date
$shell = Start-Process powershell -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $launch) -PassThru -WindowStyle Minimized
try {
    if ($Drive) {
        # Le journal de cette partie, puis la dernière ligne de fréquence d'images : dans le monde à 1 500 dessins.
        # Le jeu lit ce fichier pendant qu'on y ajoute : une écriture refusée est refaite
        # (une erreur ici arrêtait l'essai, run L6).
        $key = {
            param($k, $hold)
            for ($try = 0; $try -lt 20; $try++) {
                try { Add-Content -Path $keysFile -Value ("{0} {1}" -f $k, $hold) -Encoding ASCII -ErrorAction Stop; return }
                catch { Start-Sleep -Milliseconds 50 }
            }
            Write-Host "touche $k pas écrite"
        }
        $arrived = $null
        while (-not $arrived -and ((Get-Date) - $began).TotalSeconds -lt $MaxMenu) {
            Start-Sleep -Seconds 3
            if ($shell.HasExited) { break }
            $cur = Get-ChildItem $logs -Filter 'foxhound-*.log' -ErrorAction SilentlyContinue | Where-Object { $_.FullName -notin $before } | Sort-Object LastWriteTime | Select-Object -Last 1
            $drawsNow = 0
            if ($cur) {
                # Le jeu écrit le journal pendant la lecture : une lecture ratée attend le tour suivant
                # (une erreur ici arrêtait l'essai et fermait le jeu).
                try {
                    $tail = Get-Content $cur.FullName -Tail 200 -ErrorAction Stop | Where-Object { $_ -match ' (\d+) draws/frame, dropped' } | Select-Object -Last 1
                    if ($tail -match ' (\d+) draws/frame, dropped') { $drawsNow = [int]$Matches[1] }
                } catch { }
            }
            if ($drawsNow -ge 1500) { $arrived = Get-Date; break }
            # Rien tant que la fenêtre ne dessine pas (le chargement des shaders) : Entrée sinon.
            if (((Get-Date) - $began).TotalSeconds -ge 15) { & $key 'Enter' 0.2 }
        }
        if ($arrived) {
            Write-Host ("dans le monde {0:N0} s après le lancement" -f ($arrived - $began).TotalSeconds)
            # Le parcours, depuis l'arrivée : 20 s pour la caméra et les textures, marche 60 s dont 60 s de course, puis marche.
            Start-Sleep -Seconds 20
            & $key 'W' 60
            & $key 'Shift' 60
            Start-Sleep -Seconds 65
            & $key 'W' 40
            while (((Get-Date) - $arrived).TotalSeconds -lt $InWorld -and -not $shell.HasExited) { Start-Sleep -Seconds 2 }
        } else {
            Write-Host "pas dans le monde après $MaxMenu s"
        }
    } else {
        while (((Get-Date) - $began).TotalSeconds -lt $Seconds) {
            Start-Sleep -Seconds 5
            if ($shell.HasExited) { break }
        }
    }
} finally {
    Remove-Item $keysFile -ErrorAction SilentlyContinue
    Get-Process victory -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Seconds 2
    if (-not $shell.HasExited) { Stop-Process -Id $shell.Id -Force -ErrorAction SilentlyContinue }
    Remove-Item $launch -ErrorAction SilentlyContinue
    if (Test-Path $aside) { Move-Item $aside $menuFile -Force }
}
$log = Get-ChildItem $logs -Filter 'foxhound-*.log' | Where-Object { $_.FullName -notin $before } | Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $log) { throw 'pas de journal' }

# Les lignes de fréquence d'images : heure, fps, ms, préparation, dessins, abandonnés, pipelines en cours.
$rows = foreach ($line in Get-Content $log.FullName) {
    $l = $line -replace "$([char]27)\[[0-9;]*m", ''
    if ($l -match '^\S+T(\d\d):(\d\d):(\d\d)\.\d+Z\s+INFO victory_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) preparing.*\), (\d+) draws/frame, dropped (\d+) without a host pipeline \((\d+) being made\)') {
        [pscustomobject]@{ T = [int]$Matches[1] * 3600 + [int]$Matches[2] * 60 + [int]$Matches[3]; Fps = [double]$Matches[4]; Ms = [double]$Matches[5]
            Prep = [double]$Matches[6]; Draws = [int]$Matches[7]; Dropped = [int]$Matches[8]; Making = [int]$Matches[9] }
    }
}
$shown = foreach ($line in Get-Content $log.FullName) {
    if ($line -match 'DLSS Frame Generation: (\d+) presents with it on, \d+ off, (\d+) frames shown') { [int]$Matches[2] }
}
# A line a second with frame generation: presents (frames rendered) and frames shown in that second.
$perSecond = foreach ($line in Get-Content $log.FullName) {
    $l = $line -replace "$([char]27)\[[0-9;]*m", ''
    if ($l -match '^\S+T(\d\d):(\d\d):(\d\d)\.\d+Z.*DLSS Frame Generation: (\d+) presents with it on, (\d+) off, (\d+) frames shown') {
        [pscustomobject]@{ T = [int]$Matches[1] * 3600 + [int]$Matches[2] * 60 + [int]$Matches[3]; Rendered = [int]$Matches[4] + [int]$Matches[5]; Shown = [int]$Matches[6] }
    }
}
function Median($xs) { $s = @($xs | Sort-Object); if (-not $s.Count) { return 0 }; $s[[int][math]::Floor($s.Count / 2)] }
$world = @($rows | Where-Object { $_.Draws -ge $MinDraws })
$firstWorld = if ($world.Count) { $world[0].T } else { $null }
$last = if ($rows.Count) { $rows[-1].T } else { 0 }
$window = @($world | Where-Object { $_.T -ge $last - $Measure })
$line = '{0:yyyy-MM-dd HH:mm} {1,-14} monde={2,4}s lignes={3,2} fps={4,5:N1} ms={5,6:N1} prep={6,5:N1} dessins={7,5} abandonnés={8,4} en_cours={9,4} affichées/s={10,5:N1} journal={11}' -f `
    (Get-Date), $Name, $(if ($null -ne $firstWorld) { $firstWorld - $rows[0].T } else { -1 }), $window.Count,
    (Median ($window | ForEach-Object Fps)), (Median ($window | ForEach-Object Ms)), (Median ($window | ForEach-Object Prep)),
    (Median ($window | ForEach-Object Draws)), (Median ($window | ForEach-Object Dropped)), (Median ($window | ForEach-Object Making)),
    $(if ($shown) { (Median ($shown | Select-Object -Last 40)) } else { 0 }), $log.Name
$secs = @($perSecond | Where-Object { $_.T -ge $last - $Measure -and $_.Rendered -ge 5 })
if ($secs.Count) {
    function Pct($xs, $f) { $s = @($xs | Sort-Object); $s[[int][math]::Floor(($s.Count - 1) * $f)] }
    $r = $secs | ForEach-Object Rendered; $v = $secs | ForEach-Object Shown
    $line += ' | par seconde ({0} s) : calculées min {1} p5 {2}, affichées min {3} p5 {4}, secondes sous 30 affichées {5}' -f `
        $secs.Count, (Pct $r 0), (Pct $r 0.05), (Pct $v 0), (Pct $v 0.05), @($secs | Where-Object { $_.Shown -lt 30 }).Count
}
Add-Content -Path $results -Value $line -Encoding UTF8
Write-Output $line
