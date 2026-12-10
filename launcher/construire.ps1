# Construit, à la racine du dépôt, « Vyron.exe » (le lanceur : Commun.cs, Lanceur.cs, Reglages.cs pour les pages
# Console et Image, EnLigne.cs pour le compte et les serveurs) et « Installer Vyron.exe » (Commun.cs +
# Installateur.cs, le lanceur dedans).
# Rien à installer : le compilateur C# de .NET Framework 4 et WPF sont dans Windows.
#   powershell -NoProfile -ExecutionPolicy Bypass -File launcher\construire.ps1
# L'icône est dessinée ici à chaque construction (icone.ico, et icone-apercu.png pour la voir en grand) : le V de
# Vyron sur un carré d'encre bordé de la lame, comme web/public/favicon.svg du site vyron-web.
$ErrorActionPreference = 'Stop'
$ici = $PSScriptRoot
$repo = Split-Path $ici -Parent
Add-Type -AssemblyName PresentationCore, WindowsBase

$net = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$csc = Join-Path $net 'csc.exe'
if (-not (Test-Path $csc)) { throw "Pas de $csc (.NET Framework 4)." }
$wpf = Join-Path $net 'WPF'
$sortie = Join-Path $repo 'Vyron.exe'
$installateur = Join-Path $repo 'Installer Vyron.exe'
if (Get-Process -Name 'Vyron', 'Installer Vyron', 'GTA VI', 'Installer GTA VI' -ErrorAction SilentlyContinue) {
    throw 'Le lanceur ou l''installateur est ouvert : ferme-le avant de le reconstruire.'
}

# 1. icone.ico, en 256, 64, 48, 32, 24 et 16 pixels (PNG dans l'ICO), dessinée en 64 x 64 puis mise à l'échelle.
function Degrade([double]$x1, [double]$y1, [double]$x2, [double]$y2, [object[]]$arrets) {
    $g = New-Object Windows.Media.LinearGradientBrush
    $g.StartPoint = New-Object Windows.Point($x1, $y1)
    $g.EndPoint = New-Object Windows.Point($x2, $y2)
    for ($i = 0; $i -lt $arrets.Count; $i += 2) {
        $g.GradientStops.Add((New-Object Windows.Media.GradientStop([Windows.Media.ColorConverter]::ConvertFromString($arrets[$i]), [double]$arrets[$i + 1])))
    }
    $g.Freeze()
    return $g
}
$encre = New-Object Windows.Media.SolidColorBrush([Windows.Media.ColorConverter]::ConvertFromString('#0A0816'))
$bord = Degrade 0 0 1 1 @('#A21CF0', 0, '#19D3F2', 1)
$chrome = Degrade 0 0 0 1 @('#FFFFFF', 0, '#C9CCD6', 0.6, '#8E92A3', 1)
$lame = Degrade 1 0 0 1 @('#B21CF2', 0, '#4636E8', 0.5, '#16D9F5', 1)
$bras = [Windows.Media.Geometry]::Parse('M1.7,14.2 L21.7,14.2 58.3,60 50,73.3 Z')
$tranchant = [Windows.Media.Geometry]::Parse('M50,76.7 L57.5,46.7 88.3,15 132.5,1.7 111.7,18.3 61.7,65 Z')

function Rendre([int]$Taille) {
    $visuel = New-Object Windows.Media.DrawingVisual
    $dc = $visuel.RenderOpen()
    $k = $Taille / 64.0
    $dc.PushTransform((New-Object Windows.Media.ScaleTransform($k, $k)))
    $dc.DrawRoundedRectangle($encre, (New-Object Windows.Media.Pen($bord, 3)), (New-Object Windows.Rect(2, 2, 60, 60)), 13, 13)
    $dc.PushTransform((New-Object Windows.Media.TranslateTransform(8, 17)))
    $dc.PushTransform((New-Object Windows.Media.ScaleTransform(0.36, 0.36)))
    $dc.DrawGeometry($chrome, $null, $bras)
    $dc.DrawGeometry($lame, $null, $tranchant)
    $dc.Pop(); $dc.Pop(); $dc.Pop()
    $dc.Close()
    $rtb = New-Object Windows.Media.Imaging.RenderTargetBitmap($Taille, $Taille, 96, 96, [Windows.Media.PixelFormats]::Pbgra32)
    $rtb.Render($visuel)
    $png = New-Object Windows.Media.Imaging.PngBitmapEncoder
    $png.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($rtb))
    $ms = New-Object IO.MemoryStream
    $png.Save($ms)
    return , $ms.ToArray()
}
$tailles = 256, 64, 48, 32, 24, 16
$images = foreach ($t in $tailles) { , (Rendre $t) }
$ico = Join-Path $ici 'icone.ico'
$ms = New-Object IO.MemoryStream
$w = New-Object IO.BinaryWriter($ms)
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$tailles.Count)
$decalage = 6 + 16 * $tailles.Count
for ($i = 0; $i -lt $tailles.Count; $i++) {
    $t = $tailles[$i]
    $w.Write([byte]($t % 256)); $w.Write([byte]($t % 256)); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$images[$i].Length); $w.Write([uint32]$decalage)
    $decalage += $images[$i].Length
}
foreach ($octets in $images) { $w.Write($octets) }
$w.Flush()
[IO.File]::WriteAllBytes($ico, $ms.ToArray())
[IO.File]::WriteAllBytes((Join-Path $ici 'icone-apercu.png'), $images[0])

# 2. La compilation.
$communs = @(
    '/nologo', '/target:winexe', '/optimize+', '/codepage:65001', '/platform:anycpu',
    "/win32icon:$ico", "/resource:$ico,VictoryLanceur.icone.ico",
    "/reference:$wpf\PresentationFramework.dll", "/reference:$wpf\PresentationCore.dll",
    "/reference:$wpf\WindowsBase.dll", "/reference:$net\System.Xaml.dll"
)
# (Les options avant les fichiers : après un fichier, ce csc prenait /out pour un module à ajouter.)
$commun = Join-Path $ici 'Commun.cs'
# EnLigne.cs : le compte et les serveurs (DPAPI pour garder le jeton : System.Security).
& $csc @communs "/out:$sortie" "/reference:$net\System.Security.dll" $commun (Join-Path $ici 'Lanceur.cs') (Join-Path $ici 'Reglages.cs') (Join-Path $ici 'EnLigne.cs')
if ($LASTEXITCODE -ne 0) { throw "La compilation du lanceur a échoué (code $LASTEXITCODE)." }
Write-Host "Construit : $sortie"
& $csc @communs "/out:$installateur" "/resource:$sortie,VictoryLanceur.lanceur.exe" `
    "/reference:$net\System.Windows.Forms.dll" "/reference:$net\Microsoft.CSharp.dll" $commun (Join-Path $ici 'Installateur.cs')
if ($LASTEXITCODE -ne 0) { throw "La compilation de l'installateur a échoué (code $LASTEXITCODE)." }
Write-Host "Construit : $installateur"

# 3. Les exe d'avant le nom de Vyron (GTA VI.exe, Installer GTA VI.exe) : retirés du dépôt. Un lanceur GTA VI encore
# installé ne leur passe plus la main ; « Installer Vyron.exe » le remplace.
foreach ($vieux in 'GTA VI.exe', 'Installer GTA VI.exe') {
    $chemin = Join-Path $repo $vieux
    if (Test-Path -LiteralPath $chemin) { Remove-Item -LiteralPath $chemin; Write-Host "Retiré : $chemin" }
}
