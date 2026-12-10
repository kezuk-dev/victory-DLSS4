// Vyron.exe : le lanceur de victory-DLSS4, à la place du menu de Jouer.cmd (qui reste là). Il s'appelait GTA VI.exe
// jusqu'au 10 décembre 2026.
// Construit par launcher\construire.ps1 avec le compilateur C# de .NET Framework 4 qu'a tout Windows (C# 5, WPF).
//
// Il lance scripts\play-fusion.ps1 -Gui comme Jouer.cmd, sa sortie dans %LOCALAPPDATA%\victory\lanceur-sortie.txt,
// qu'il lit pour l'écran de chargement : les lignes « @@etape … » du script (sauvegarde, shaders, pipelines,
// lancement) et l'avancement que victory.exe écrit (« 3000 shaders in the cache », « 3000 of 8000 »).
// Passer par un fichier et non un tuyau : le jeu ne dépend pas de cette fenêtre, la fermer ne l'arrête pas.
//
//   "Vyron.exe"          la fenêtre
//   "Vyron.exe" 1..5     lance cette version tout de suite (comme Jouer.cmd 1..5)
//   "Vyron.exe" --capture fichier.png [menu|chargement|chargement2|message|console|image|compte|serveurs]
//                        une image de la fenêtre, sans l'ouvrir
//
// Installé hors du dépôt par « Installer Vyron.exe » (Installateur.cs), il retrouve le dépôt par la ligne
// depot= de %LOCALAPPDATA%\victory\lanceur.txt, et passe la main au Vyron.exe du dépôt s'il a été reconstruit
// depuis : la copie installée ne vieillit pas.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Ellipse = System.Windows.Shapes.Ellipse;
using Rectangle = System.Windows.Shapes.Rectangle;

[assembly: AssemblyTitle("Vyron")]
[assembly: AssemblyDescription("Le lanceur de victory-DLSS4")]
[assembly: AssemblyProduct("Vyron")]
[assembly: AssemblyVersion("2.0.0.0")]

namespace VictoryLanceur
{
    static class Program
    {
        [STAThread]
        static int Main(string[] args)
        {
            string capture = null, vue = "menu", mode = null;
            for (int i = 0; i < args.Length; i++)
            {
                if (args[i] == "--capture" && i + 1 < args.Length)
                {
                    capture = args[++i];
                    if (i + 1 < args.Length) vue = args[++i];
                }
                else if (Regex.IsMatch(args[i], "^[1-5]$")) mode = args[i];
            }
            if (capture != null)
            {
                new Application();
                return new Lanceur(null, true).Capturer(capture, vue) ? 0 : 1;
            }
            var plusRecent = Lanceur.PlusRecent();
            if (plusRecent != null)
            {
                try
                {
                    using (Process.Start(new ProcessStartInfo(plusRecent, string.Join(" ", args)) { UseShellExecute = false })) { }
                    return 0;
                }
                catch (Exception) { }
            }
            bool seul;
            using (var verrou = new Mutex(true, "Vyron-Lanceur", out seul))
            {
                if (!seul) { Ramener(); return 0; }
                var app = new Application();
                return app.Run(new Lanceur(mode));
            }
        }

        // Déjà ouvert : la fenêtre déjà là revient devant.
        static void Ramener()
        {
            var moi = Process.GetCurrentProcess();
            foreach (var p in Process.GetProcessesByName(moi.ProcessName))
            {
                if (p.Id == moi.Id || p.MainWindowHandle == IntPtr.Zero) continue;
                if (Natif.IsIconic(p.MainWindowHandle)) Natif.ShowWindow(p.MainWindowHandle, 9);
                Natif.SetForegroundWindow(p.MainWindowHandle);
            }
        }
    }

    // Une version du jeu (les modes de scripts\play-fusion.ps1).
    sealed class Mode
    {
        public readonly string Id, Machine, Titre, Generation, Mesure, Detail;
        public readonly bool Conseillee;

        public Mode(string id, string machine, string titre, string generation, string mesure, string detail, bool conseillee)
        {
            Id = id; Machine = machine; Titre = titre; Generation = generation; Mesure = mesure; Detail = detail; Conseillee = conseillee;
        }

        public string Court { get { return Machine + ", " + Titre; } }
        public bool Mesuree { get { return Mesure.StartsWith("≈"); } }

        // Chiffres mesurés sur ce PC (LISEZMOI-FUSION.md, séries BJ à BM pour la 1) ; 4 et 5 ne le sont pas.
        public static readonly Mode[] Tous =
        {
            new Mode("1", "Series S", "DLSS Performance", "Sans génération d'images", "≈ 26 fps",
                "19 à 21 fps dans les scènes chargées ; textures complètes", true),
            new Mode("2", "Series S", "DLSS Qualité", "Sans génération d'images", "≈ 25 fps",
                "Un peu plus net que la 1, environ une image par seconde en moins", false),
            new Mode("3", "Series S", "DLSS Qualité", "Génération d'images 2x", "≈ 40 im/s",
                "Images affichées, une sur deux générée ; moins de textures", false),
            new Mode("4", "Series X, 1080p", "DLSS Performance", "Génération d'images 2x", "Non mesurée",
                "Plus de détails au loin, plus lourde", false),
            new Mode("5", "Series X, 1080p", "DLSS Qualité", "Génération d'images 2x", "Non mesurée",
                "La plus nette et la plus lourde", false),
        };
    }

    // Une version dans la liste : sa touche (1 à 5), son nom, sa console et ce qu'elle donne sur ce PC. La version
    // choisie prend la lame à gauche.
    sealed class Rangee : Border
    {
        static readonly Brush FondC = ChoisieFond(), BordTouche = Th.B("#33FFFFFF"), BordToucheC = Th.B("#99FFFFFF");
        public readonly Mode Mode;
        public event Action<Rangee> Choix, Double;
        readonly Border trait, touche;
        readonly TextBlock toucheTexte;
        bool choisie, dessus;

        static Brush ChoisieFond()
        {
            var g = new LinearGradientBrush(Color.FromArgb(0x38, 0x8A, 0x2C, 0xF0), Color.FromArgb(0x10, 0x46, 0x36, 0xE8), 0);
            g.Freeze();
            return g;
        }

        public Rangee(Mode m)
        {
            Mode = m;
            CornerRadius = new CornerRadius(8);
            Height = 62;
            Margin = new Thickness(0, 0, 0, 6);
            Cursor = Cursors.Hand;
            SnapsToDevicePixels = true;

            var g = new Grid();
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(16) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(46) });
            g.ColumnDefinitions.Add(new ColumnDefinition());
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            trait = new Border
            {
                Width = 3, Margin = new Thickness(0, 14, 0, 14), CornerRadius = new CornerRadius(1.5),
                HorizontalAlignment = HorizontalAlignment.Left, Background = Marque.LameCouleurs,
            };
            g.Children.Add(trait);

            toucheTexte = Th.D(m.Id, 14, Th.Doux, FontWeights.SemiBold);
            toucheTexte.HorizontalAlignment = HorizontalAlignment.Center;
            touche = new Border
            {
                Width = 28, Height = 28, CornerRadius = new CornerRadius(6), BorderThickness = new Thickness(1),
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center,
                Child = toucheTexte, ToolTip = "Touche " + m.Id,
            };
            Grid.SetColumn(touche, 1);
            g.Children.Add(touche);

            var milieu = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            var haut = new StackPanel { Orientation = Orientation.Horizontal };
            haut.Children.Add(Th.D(m.Titre, 19, Th.Blanc, FontWeights.SemiBold));
            if (m.Conseillee)
            {
                var conseil = new Border
                {
                    CornerRadius = new CornerRadius(4), BorderBrush = Th.Signal, BorderThickness = new Thickness(1),
                    Padding = new Thickness(6, 0, 6, 1), Margin = new Thickness(10, 1, 0, 0), VerticalAlignment = VerticalAlignment.Center,
                    Child = Th.T("Conseillée", 11, Th.Signal, FontWeights.SemiBold),
                };
                haut.Children.Add(conseil);
            }
            milieu.Children.Add(haut);
            var sous = Th.T(m.Machine + ", " + m.Generation.ToLower(CultureInfo.GetCultureInfo("fr-FR")), 12.5, Th.Pale, FontWeights.Normal);
            sous.Margin = new Thickness(0, 1, 0, 0);
            milieu.Children.Add(sous);
            Grid.SetColumn(milieu, 2);
            g.Children.Add(milieu);

            var mesure = m.Mesuree ? Th.D(m.Mesure, 18, Th.Signal, FontWeights.SemiBold) : Th.T(m.Mesure, 12.5, Th.Pale, FontWeights.Normal);
            mesure.Margin = new Thickness(12, 0, 18, 0);
            Grid.SetColumn(mesure, 3);
            g.Children.Add(mesure);
            Child = g;

            MouseEnter += delegate { dessus = true; Peindre(); };
            MouseLeave += delegate { dessus = false; Peindre(); };
            MouseLeftButtonDown += (s, e) =>
            {
                e.Handled = true;
                if (e.ClickCount == 2) { if (Double != null) Double(this); }
                else if (Choix != null) Choix(this);
            };
            Peindre();
        }

        public bool Choisie
        {
            get { return choisie; }
            set { choisie = value; Peindre(); }
        }

        void Peindre()
        {
            Background = choisie ? FondC : dessus ? Th.RangeeDessus : Th.Rangee;
            trait.Visibility = choisie ? Visibility.Visible : Visibility.Hidden;
            touche.BorderBrush = choisie ? BordToucheC : BordTouche;
            toucheTexte.Foreground = choisie ? Th.Blanc : Th.Doux;
        }
    }

    sealed partial class Lanceur : Window
    {
        // La surface est dessinée en 1280 x 860, mise à l'échelle de l'écran. À gauche (marge 56) la version choisie
        // et la liste ; à droite le grand V, sa pointe posée sur JOUER (le milieu de JOUER en x = Pointe).
        const double L = 1280, H = 860, Marge = 56, Utile = L - 2 * Marge;
        const double JouerG = 772, JouerL = L - Marge - JouerG, JouerH = 120, BasListe = 770, Pointe = JouerG + JouerL / 2;
        static readonly CultureInfo Fr = new CultureInfo("fr-FR");
        static readonly string[] ReglagesDeVersion = { "VICTORY_MENU_CONSOLE", "VICTORY_MENU_DLSS", "VICTORY_MENU_FRAMEGEN", "VICTORY_MENU_RES", "VICTORY_MENU_FPS" };

        readonly string depot, script, donnees, sortie, memoire;
        readonly Grid surface = new Grid();
        readonly string modeDirect;
        bool capture, forcer;

        Grid menu, chargement, voile;
        StackPanel barre;
        Rangee[] cartes;
        Mode choisi = Mode.Tous[0];
        TextBlock jouerSous, statut, banniereTexte, toastTexte;
        TextBlock hMachine, hTitre, hGeneration, hMesure, hDetail;
        Border banniere, toast;
        UIElement lueur;
        TextBlock chTitre, chSous, chDetail, chPourcent, chTemps;
        Border remplissage;
        readonly TranslateTransform glisse = new TranslateTransform();
        StackPanel etapesPile;
        Bouton annuler;
        readonly List<Etape> etapes = new List<Etape>();
        TextBlock vTitre;
        TextBox vTexte;
        StackPanel vBoutons;
        Choix vEchap;
        bool voileOuvert;

        // Ce qui tourne : cmd.exe, qui garde powershell, qui garde victory.exe.
        enum Quoi { Jeu, Shaders }
        Process proc;
        Quoi quoi;
        bool jeuVu, annule, enJeu;
        string etape, journal;
        int? codeJeu;
        long lu;
        readonly List<byte> reste = new List<byte>();
        readonly Queue<string> derniers = new Queue<string>();
        DateTime debutEtape;
        int shadersTotal;
        readonly DispatcherTimer minuterie = new DispatcherTimer();

        public Lanceur(string modeDirect, bool pourCapture = false)
        {
            this.modeDirect = modeDirect;
            capture = pourCapture;
            depot = TrouverDepot();
            script = depot == null ? null : Path.Combine(depot, @"scripts\play-fusion.ps1");
            donnees = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "victory");
            sortie = Path.Combine(donnees, "lanceur-sortie.txt");
            memoire = Path.Combine(donnees, "lanceur.txt");
            LireMemoire();

            Title = "Vyron";
            Icon = Th.IconeFenetre();
            WindowStyle = WindowStyle.None;
            ResizeMode = ResizeMode.CanMinimize;
            Background = Th.Fond;
            UseLayoutRounding = true;
            var zone = SystemParameters.WorkArea;
            double k = Math.Min(1.0, Math.Min(zone.Width * 0.94 / L, zone.Height * 0.94 / H));
            Width = Math.Round(L * k);
            Height = Math.Round(H * k);
            WindowStartupLocation = WindowStartupLocation.CenterScreen;

            surface.Width = L; surface.Height = H;
            surface.ClipToBounds = true;
            surface.Background = Th.Fond;
            TextOptions.SetTextFormattingMode(surface, TextFormattingMode.Ideal);
            Construire();
            if (!capture) Content = new Viewbox { Child = surface, Stretch = Stretch.Uniform };

            minuterie.Interval = TimeSpan.FromMilliseconds(200);
            minuterie.Tick += delegate { Tic(); };
            SourceInitialized += delegate
            {
                // Coins arrondis de Windows 11 (sans effet ailleurs).
                int arrondi = 2;
                try { Natif.DwmSetWindowAttribute(new WindowInteropHelper(this).Handle, 33, ref arrondi, 4); } catch { }
            };
            PreviewKeyDown += Touche;
            Closing += Fermeture;
            Loaded += delegate
            {
                if (modeDirect == null) return;
                var c = cartes.FirstOrDefault(x => x.Mode.Id == modeDirect);
                if (c != null) Choisir(c);
                Demarrer(Quoi.Jeu, null);
            };
        }

        // Le dépôt : un dossier au-dessus de l'exe ; sinon celui que l'installateur (ou un lancement d'avant) a noté
        // dans lanceur.txt, comme Jouer.cmd copié ailleurs.
        internal static string TrouverDepot()
        {
            var ici = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
            for (var d = new DirectoryInfo(ici); d != null; d = d.Parent)
                if (EstUnDepot(d.FullName)) return d.FullName;
            try
            {
                var memoire = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"victory\lanceur.txt");
                if (File.Exists(memoire))
                    foreach (var l in File.ReadAllLines(memoire))
                        if (l.StartsWith("depot=") && EstUnDepot(l.Substring(6).Trim())) return l.Substring(6).Trim();
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            return null;
        }

        static bool EstUnDepot(string dossier)
        {
            try { return File.Exists(Path.Combine(dossier, @"scripts\play-fusion.ps1")); }
            catch (ArgumentException) { return false; }
        }

        // Le Vyron.exe du dépôt, s'il n'est pas celui-ci et a été construit après lui (5 s de marge).
        internal static string PlusRecent()
        {
            var moi = Assembly.GetExecutingAssembly().Location;
            var depot = TrouverDepot();
            if (depot == null) return null;
            var la = Path.Combine(depot, "Vyron.exe");
            if (!File.Exists(la) || string.Equals(Path.GetFullPath(la), Path.GetFullPath(moi), StringComparison.OrdinalIgnoreCase)) return null;
            return File.GetLastWriteTimeUtc(la) > File.GetLastWriteTimeUtc(moi).AddSeconds(5) ? la : null;
        }

        // ---------------------------------------------------------------------------------------------------
        // La fenêtre.

        // Le fond : l'encre, et le V de Vyron en grand à droite, coupé par le bord, la pointe au-dessus de JOUER, avec
        // une lumière sous la pointe et la lueur de la lame (qui respire pendant la préparation : Lueur).
        void ConstruireFond()
        {
            const double k = 5.4;
            double x = Pointe - Marque.Pointe.X * k, y = BasListe - JouerH - 24 - Marque.Pointe.Y * k;
            var scene = new Canvas { Width = L, Height = H, IsHitTestVisible = false };
            var sol = new Ellipse
            {
                Width = 820, Height = 340,
                Fill = new RadialGradientBrush(Color.FromArgb(0x52, 0x46, 0x36, 0xE8), Color.FromArgb(0, 0x46, 0x36, 0xE8)),
            };
            Canvas.SetLeft(sol, Pointe - 410);
            Canvas.SetTop(sol, BasListe - JouerH - 170);
            scene.Children.Add(sol);
            var halo = Marque.Lueur(k, 64);
            halo.Opacity = 0.55;
            Canvas.SetLeft(halo, x);
            Canvas.SetTop(halo, y);
            scene.Children.Add(halo);
            lueur = halo;
            var v = Marque.Dessin(k);
            Canvas.SetLeft(v, x);
            Canvas.SetTop(v, y);
            scene.Children.Add(v);
            surface.Children.Add(scene);
        }

        // Pendant la préparation, la lueur de la lame respire (seule animation qui ne répond pas à un clic) ; arrêtée
        // en jeu, et si Windows coupe les animations.
        void Lueur(bool vive)
        {
            if (lueur == null) return;
            if (!vive || capture || !SystemParameters.ClientAreaAnimation)
            {
                lueur.BeginAnimation(UIElement.OpacityProperty, null);
                lueur.Opacity = 0.55;
                return;
            }
            lueur.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(0.3, 0.95, TimeSpan.FromSeconds(1.6))
            {
                AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever,
                EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
            });
        }

        void Construire()
        {
            ConstruireFond();

            // En haut à gauche, le nom ; à droite : image, vérifier, refaire les shaders, le multijoueur, la console,
            // réduire, fermer.
            var mot = Th.Mot(22);
            mot.HorizontalAlignment = HorizontalAlignment.Left;
            mot.VerticalAlignment = VerticalAlignment.Top;
            mot.Margin = new Thickness(Marge, 22, 0, 0);
            mot.IsHitTestVisible = false;
            surface.Children.Add(mot);
            var haut = new StackPanel
            {
                Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 16, 16, 0),
            };
            barre = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 6, 0) };
            var verifier = Bouton.Pilule("\uE9D9", "Vérifier");
            verifier.ToolTip = "Ce qui est prêt : jeu, couche, DLSS, mémoire, cache de shaders";
            verifier.Clic += Verifier;
            var refaire = Bouton.Pilule("\uE72C", "Refaire les shaders");
            refaire.ToolTip = "Traduire à nouveau les shaders et refaire les pipelines (après une mise à jour du pilote NVIDIA)";
            refaire.Clic += () => Demarrer(Quoi.Shaders, null);
            var reglagesImage = Bouton.Pilule("", "Image");
            reglagesImage.ToolTip = "Luminosité (gamma), brume au loin, lumière indirecte ; et la distance de vue";
            reglagesImage.Clic += MontrerReglages;
            barre.Children.Add(reglagesImage);
            barre.Children.Add(verifier);
            barre.Children.Add(refaire);
            haut.Children.Add(barre);
            // Le multijoueur (EnLigne.cs) : la liste des serveurs et le compte.
            AjouterPilulesEnLigne(haut);
            var console = Bouton.Pilule("", "Console");
            console.ToolTip = "Ce que le jeu et sa préparation écrivent, en direct";
            console.Clic += MontrerConsole;
            haut.Children.Add(console);
            var reduire = Bouton.DeFenetre("\uE921", false);
            reduire.Clic += () => WindowState = WindowState.Minimized;
            var fermer = Bouton.DeFenetre("\uE8BB", true);
            fermer.Clic += Close;
            haut.Children.Add(reduire);
            haut.Children.Add(fermer);
            surface.Children.Add(haut);

            ConstruireMenu();
            ConstruireChargement();
            ConstruireVoile();
            ConstruireConsole();
            ConstruireReglages();
            ConstruireEnLigne();

            toastTexte = Th.T("", 13.5, Th.Blanc, FontWeights.SemiBold);
            toast = new Border
            {
                CornerRadius = new CornerRadius(8), Background = Th.Boite, BorderBrush = Th.BordBoite,
                BorderThickness = new Thickness(1), Padding = new Thickness(18, 8, 18, 9),
                HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, 64, 0, 0), Opacity = 0, IsHitTestVisible = false, Child = toastTexte,
            };
            surface.Children.Add(toast);

            // Déplacer la fenêtre en la tirant par le fond.
            surface.MouseLeftButtonDown += (s, e) =>
            {
                if (e.ButtonState != MouseButtonState.Pressed || capture) return;
                try { DragMove(); } catch (InvalidOperationException) { }
            };
        }

        void ConstruireMenu()
        {
            menu = new Grid();

            // La version choisie, en grand.
            var tete = new StackPanel
            {
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(Marge, 140, 0, 0), Width = JouerG - Marge - 120, IsHitTestVisible = false,
            };
            var l1 = new StackPanel { Orientation = Orientation.Horizontal };
            hMachine = Th.D("", 16, Th.Doux, FontWeights.SemiBold);
            l1.Children.Add(hMachine);
            tete.Children.Add(l1);
            hTitre = Th.D("", 72, Th.Blanc, FontWeights.Bold, true);
            hTitre.Margin = new Thickness(-3, -2, 0, -6);
            tete.Children.Add(hTitre);
            hGeneration = Th.T("", 17, Th.Doux, FontWeights.Normal);
            tete.Children.Add(hGeneration);
            var l4 = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 16, 0, 0) };
            hMesure = Th.D("", 24, Th.Signal, FontWeights.SemiBold);
            l4.Children.Add(hMesure);
            hDetail = Th.T("", 13.5, Th.Pale, FontWeights.Normal);
            hDetail.Margin = new Thickness(14, 3, 0, 0);
            hDetail.TextWrapping = TextWrapping.Wrap;
            hDetail.MaxWidth = 380;
            l4.Children.Add(hDetail);
            tete.Children.Add(l4);
            menu.Children.Add(tete);

            // Ce que le menu F1 a enregistré, qui passe avant la version choisie.
            var bp = new DockPanel();
            var attention = Th.Icone("", 14, Th.Jaune);
            attention.VerticalAlignment = VerticalAlignment.Top;
            attention.Margin = new Thickness(0, 2, 10, 0);
            DockPanel.SetDock(attention, Dock.Left);
            bp.Children.Add(attention);
            var effacer = Bouton.Lien("Effacer ce choix");
            effacer.ToolTip = "Retire de victory-settings.txt la console, le DLSS, la génération d'images et le plafond d'images enregistrés par le menu F1 (les autres réglages restent)";
            effacer.Clic += EffacerF1;
            effacer.VerticalAlignment = VerticalAlignment.Center;
            effacer.Margin = new Thickness(10, 0, 0, 0);
            DockPanel.SetDock(effacer, Dock.Right);
            bp.Children.Add(effacer);
            banniereTexte = Th.T("", 13, Th.Doux, FontWeights.Normal);
            banniereTexte.TextWrapping = TextWrapping.Wrap;
            bp.Children.Add(banniereTexte);
            banniere = new Border
            {
                CornerRadius = new CornerRadius(8), Background = Th.B("#14FFD27A"), BorderBrush = Th.B("#47FFD27A"),
                BorderThickness = new Thickness(1), Padding = new Thickness(14, 9, 6, 10), Width = JouerG - Marge - 60,
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Bottom,
                Margin = new Thickness(Marge, 0, 0, H - BasListe + 5 * 62 + 4 * 6 + 22), Child = bp,
            };
            menu.Children.Add(banniere);

            // Les cinq versions.
            var liste = new StackPanel
            {
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Bottom,
                Width = JouerG - Marge - 60, Margin = new Thickness(Marge, 0, 0, H - BasListe - 6),
            };
            cartes = Mode.Tous.Select(m => new Rangee(m)).ToArray();
            foreach (var c in cartes)
            {
                c.Choix += Choisir;
                c.Double += x => { Choisir(x); Demarrer(Quoi.Jeu, null); };
                liste.Children.Add(c);
            }
            menu.Children.Add(liste);

            // JOUER, sous la pointe du V.
            var jp = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
            var jt = Th.D("Jouer", 50, Th.Blanc, FontWeights.Bold, true);
            jt.HorizontalAlignment = HorizontalAlignment.Center;
            jouerSous = Th.T("", 13.5, Th.B("#E6FFFFFF"), FontWeights.SemiBold);
            jouerSous.HorizontalAlignment = HorizontalAlignment.Center;
            jouerSous.Margin = new Thickness(0, -4, 0, 2);
            jp.Children.Add(jt);
            jp.Children.Add(jouerSous);
            var jouer = new Bouton(jp, Th.Accent, Th.AccentVif, new CornerRadius(10), new Thickness(0))
            {
                Width = JouerL, Height = JouerH, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(JouerG, BasListe - JouerH, 0, 0),
            };
            jouer.Effect = new DropShadowEffect { Color = Th.C("#6F2BEF"), BlurRadius = 44, ShadowDepth = 0, Opacity = 0.6 };
            jouer.ToolTip = "Entrée";
            jouer.Clic += () => Demarrer(Quoi.Jeu, null);
            menu.Children.Add(jouer);

            var pied = new Grid { VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(Marge, 0, Marge, 26) };
            pied.Children.Add(Th.T("En jeu : F1 ouvre les réglages, F3 les statistiques", 12.5, Th.Pale, FontWeights.Normal));
            statut = Th.T("", 12.5, Th.Pale, FontWeights.Normal);
            statut.HorizontalAlignment = HorizontalAlignment.Right;
            pied.Children.Add(statut);
            menu.Children.Add(pied);
            surface.Children.Add(menu);

            Choisir(cartes.First(c => c.Mode == choisi));
            Rafraichir();
        }

        void ConstruireChargement()
        {
            chargement = new Grid
            {
                VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(Marge, 0, Marge, 34),
                Visibility = Visibility.Collapsed, Opacity = 0,
            };
            for (int i = 0; i < 5; i++) chargement.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

            var l0 = new Grid();
            chTitre = Th.D("", 52, Th.Blanc, FontWeights.Bold, true);
            chTemps = Th.D("", 14, Th.Pale, FontWeights.Normal);
            l0.Children.Add(chTitre);

            chargement.Children.Add(l0);

            chSous = Th.T("", 15, Th.Doux, FontWeights.Normal);
            chSous.Margin = new Thickness(0, 2, 0, 0);
            Grid.SetRow(chSous, 1);
            chargement.Children.Add(chSous);

            var piste = new Border
            {
                Height = 6, CornerRadius = new CornerRadius(3), Background = Th.B("#1FFFFFFF"),
                Margin = new Thickness(0, 26, 0, 0), ClipToBounds = true,
            };
            remplissage = new Border
            {
                CornerRadius = new CornerRadius(3), Background = Th.Accent, HorizontalAlignment = HorizontalAlignment.Left,
                Width = 0, RenderTransform = glisse,
            };
            piste.Child = remplissage;
            Grid.SetRow(piste, 2);
            chargement.Children.Add(piste);

            var l3 = new Grid { Margin = new Thickness(0, 10, 0, 0) };
            chDetail = Th.T("", 13.5, Th.Doux, FontWeights.Normal);
            chPourcent = Th.D("", 15, Th.Signal, FontWeights.SemiBold);
            chTemps.Margin = new Thickness(0, 0, 14, 0);
            var droite = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
            droite.Children.Add(chTemps);
            droite.Children.Add(chPourcent);
            l3.Children.Add(chDetail);
            l3.Children.Add(droite);
            Grid.SetRow(l3, 3);
            chargement.Children.Add(l3);

            var l4 = new Grid { Margin = new Thickness(0, 22, 0, 0) };
            etapesPile = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
            l4.Children.Add(etapesPile);
            annuler = Bouton.DeMessage("Annuler", false);
            annuler.HorizontalAlignment = HorizontalAlignment.Right;
            annuler.Margin = new Thickness(0);
            annuler.Clic += Annuler;
            l4.Children.Add(annuler);
            Grid.SetRow(l4, 4);
            chargement.Children.Add(l4);
            surface.Children.Add(chargement);
        }

        void ConstruireVoile()
        {
            voile = new Grid { Background = Th.Voile, Visibility = Visibility.Collapsed, Opacity = 0 };
            var g = new Grid();
            g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            vTitre = Th.D("", 26, Th.Blanc, FontWeights.SemiBold);
            g.Children.Add(vTitre);
            vTexte = new TextBox
            {
                IsReadOnly = true, Background = Brushes.Transparent, BorderThickness = new Thickness(0),
                Foreground = Th.Doux, FontFamily = Th.Texte, FontSize = 14, TextWrapping = TextWrapping.Wrap,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Margin = new Thickness(0, 14, 0, 20),
                MaxHeight = 400, CaretBrush = Brushes.Transparent, SelectionBrush = Th.Selection,
            };
            Grid.SetRow(vTexte, 1);
            g.Children.Add(vTexte);
            vBoutons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
            Grid.SetRow(vBoutons, 2);
            g.Children.Add(vBoutons);
            var boite = new Border
            {
                Width = 800, CornerRadius = new CornerRadius(14), Background = Th.Boite,
                BorderBrush = Th.BordBoite, BorderThickness = new Thickness(1), Padding = new Thickness(30, 26, 30, 26),
                HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Child = g,
                Effect = new DropShadowEffect { Color = Colors.Black, BlurRadius = 40, ShadowDepth = 0, Opacity = 0.6 },
            };
            boite.MouseLeftButtonDown += (s, e) => e.Handled = true;
            voile.Children.Add(boite);
            surface.Children.Add(voile);
        }

        // ---------------------------------------------------------------------------------------------------
        // Le menu.

        void Choisir(Rangee c)
        {
            choisi = c.Mode;
            foreach (var x in cartes) x.Choisie = x == c;
            jouerSous.Text = choisi.Court;
            hMachine.Text = choisi.Machine;
            hTitre.Text = choisi.Titre;
            hGeneration.Text = choisi.Generation;
            hMesure.Text = choisi.Mesure;
            hMesure.Foreground = choisi.Mesuree ? Th.Signal : Th.Pale;
            hDetail.Text = choisi.Detail;
            EcrireMemoire();
        }

        // Ce qui est prêt (en bas à droite), et ce que le menu F1 a enregistré.
        void Rafraichir()
        {
            var parts = new List<string>();
            if (depot == null)
            {
                statut.Text = @"scripts\play-fusion.ps1 introuvable : place Vyron.exe dans le dossier victory-DLSS4";
                banniere.Visibility = Visibility.Collapsed;
                return;
            }
            var exe = Path.Combine(depot, @"target\release\victory.exe");
            if (File.Exists(exe))
            {
                parts.Add("Couche compilée le " + File.GetLastWriteTime(exe).ToString("d MMM 'à' HH:mm", Fr));
                var marque = Path.Combine(donnees, "fusion-shaders.txt");
                string fait = "";
                try { if (File.Exists(marque)) fait = (File.ReadLines(marque).FirstOrDefault() ?? "").Trim(); } catch (IOException) { }
                parts.Add(fait == File.GetLastWriteTimeUtc(exe).Ticks.ToString(CultureInfo.InvariantCulture)
                    ? "shaders prêts" : "shaders à traduire au lancement");
            }
            else parts.Add("couche compilée au premier lancement");
            parts.Add(File.Exists(Path.Combine(depot, @"nvidia-sdk\Streamline\bin\x64\sl.interposer.dll")) ? "DLSS prêt" : "DLSS absent");
            statut.Text = string.Join(", ", parts);

            var f1 = ChoixF1();
            banniere.Visibility = f1.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
            banniereTexte.Text = "Le menu F1 a enregistré : " + string.Join(", ", f1) + ". Ces choix passent avant la version choisie ici.";
        }

        // Les choix du menu F1 (victory-settings.txt) qui remplacent ceux de la version : scripts\play-foxhound.ps1.
        List<string> ChoixF1()
        {
            var dits = new List<string>();
            var fichier = Path.Combine(depot, "victory-settings.txt");
            if (!File.Exists(fichier)) return dits;
            string[] lignes;
            try { lignes = File.ReadAllLines(fichier); } catch (IOException) { return dits; }
            foreach (var l in lignes)
            {
                var m = Regex.Match(l, @"^\s*(VICTORY_MENU_[A-Z0-9_]+)\s*=(.*)$");
                if (!m.Success) continue;
                var v = m.Groups[2].Value.Trim();
                switch (m.Groups[1].Value)
                {
                    case "VICTORY_MENU_CONSOLE":
                        if (v == "series-s") dits.Add("Series S"); else if (v == "series-x") dits.Add("Series X");
                        break;
                    case "VICTORY_MENU_DLSS":
                        if (v == "off") dits.Add("sans DLSS");
                        else if (v == "dlaa") dits.Add("DLAA");
                        else if (v == "quality") dits.Add("DLSS Qualité");
                        else if (v == "balanced") dits.Add("DLSS Équilibré");
                        else if (v == "performance") dits.Add("DLSS Performance");
                        break;
                    case "VICTORY_MENU_FRAMEGEN":
                        if (v == "0") dits.Add("sans génération d'images");
                        else if (v == "1") dits.Add("génération d'images 2x");
                        else if (Regex.IsMatch(v, "^[2-6]$")) dits.Add("génération d'images " + v + "x");
                        break;
                    case "VICTORY_MENU_FPS":
                        int n;
                        if (int.TryParse(v, out n) && n >= 1 && n < 1000) dits.Add("plafond " + n + " im/s");
                        break;
                }
            }
            return dits;
        }

        void EffacerF1()
        {
            var fichier = Path.Combine(depot, "victory-settings.txt");
            try
            {
                var gardees = File.ReadAllLines(fichier)
                    .Where(l => !ReglagesDeVersion.Any(k => Regex.IsMatch(l, @"^\s*" + k + @"\s*=")))
                    .ToList();
                if (gardees.Any(l => Regex.IsMatch(l, @"^\s*VICTORY_"))) File.WriteAllLines(fichier, gardees);
                else File.Delete(fichier);
                Toast("Choix du menu F1 effacés : la version choisie ici s'applique.");
            }
            catch (Exception e) { Message("Menu F1", "Le fichier n'a pas pu être changé : " + e.Message, false); }
            Rafraichir();
        }

        void Touche(object s, KeyEventArgs e)
        {
            // Les pages Compte et Serveurs (EnLigne.cs).
            if (ToucheEnLigne(e)) return;
            // La console ou la page Image ouverte : Échap la ferme, les autres touches ne lancent rien.
            if (consoleOuverte || (reglagesVoile != null && reglagesVoile.Visibility == Visibility.Visible && reglagesVoile.Opacity > 0))
            {
                if (e.Key == Key.Escape)
                {
                    if (consoleOuverte) FermerConsole(); else Basculer(null, reglagesVoile);
                    e.Handled = true;
                }
                else if (e.Key == Key.Enter) e.Handled = true;
                return;
            }
            if (voileOuvert)
            {
                if (e.Key == Key.Escape && vEchap != null) { Repondre(vEchap); e.Handled = true; }
                return;
            }
            if (menu.Visibility != Visibility.Visible) return;
            int n = -1;
            if (e.Key >= Key.D1 && e.Key <= Key.D5) n = e.Key - Key.D1;
            else if (e.Key >= Key.NumPad1 && e.Key <= Key.NumPad5) n = e.Key - Key.NumPad1;
            else if (e.Key == Key.Left || e.Key == Key.Right)
            {
                int i = Array.FindIndex(cartes, c => c.Choisie) + (e.Key == Key.Left ? -1 : 1);
                n = Math.Max(0, Math.Min(cartes.Length - 1, i));
            }
            else if (e.Key == Key.Enter) { Demarrer(Quoi.Jeu, null); e.Handled = true; return; }
            if (n >= 0) { Choisir(cartes[n]); e.Handled = true; }
        }

        void Verifier()
        {
            if (script == null) return;
            Toast("Vérification…");
            Task.Run(() =>
            {
                string texte;
                try
                {
                    var si = new ProcessStartInfo(PowerShell(), "-NoProfile -ExecutionPolicy Bypass -File \"" + script + "\" -Check -Gui")
                    {
                        UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = depot,
                        RedirectStandardOutput = true, RedirectStandardError = true,
                        StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8,
                    };
                    using (var p = Process.Start(si))
                    {
                        var erreurs = p.StandardError.ReadToEndAsync();
                        texte = p.StandardOutput.ReadToEnd();
                        p.WaitForExit();
                        texte += erreurs.Result;
                    }
                }
                catch (Exception e) { texte = e.Message; }
                Dispatcher.Invoke(new Action(() => Message("Ce qui est prêt", texte.Trim(), true)));
            });
        }

        // ---------------------------------------------------------------------------------------------------
        // Le lancement et l'écran de chargement.

        static string PowerShell()
        {
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), @"WindowsPowerShell\v1.0\powershell.exe");
        }

        static bool JeuOuvert(bool fenetre)
        {
            bool oui = false;
            foreach (var p in Process.GetProcessesByName("victory"))
            {
                try { if (!fenetre || p.MainWindowHandle != IntPtr.Zero) oui = true; }
                catch (InvalidOperationException) { }
                finally { p.Dispose(); }
            }
            return oui;
        }

        void Demarrer(Quoi q, bool? avecDlss)
        {
            if (proc != null || voileOuvert) return;
            if (script == null || !File.Exists(script))
            {
                Message("Lanceur", "scripts\\play-fusion.ps1 introuvable. Place Vyron.exe dans le dossier victory-DLSS4 (ou un raccourci vers lui).", false);
                return;
            }
            if (JeuOuvert(false))
            {
                Message("Le jeu tourne déjà", "victory.exe est ouvert : ferme-le d'abord, un seul jeu à la fois.", false);
                return;
            }
            if (q == Quoi.Jeu && avecDlss == null
                && !File.Exists(Path.Combine(depot, @"nvidia-sdk\Streamline\bin\x64\sl.interposer.dll")))
            {
                Demander("Fichiers DLSS de NVIDIA",
                    "Les fichiers DLSS et génération d'images de NVIDIA ne sont pas là (environ 70 Mo, téléchargés depuis " +
                    "github.com/NVIDIA-RTX/Streamline, sous la licence de NVIDIA).\n\nSans eux, le jeu utilise sa propre " +
                    "mise à l'échelle, sans génération d'images.",
                    false,
                    new Choix("Télécharger", () => Demarrer(q, true), true),
                    new Choix("Jouer sans", () => Demarrer(q, false), false));
                return;
            }

            quoi = q;
            jeuVu = annule = enJeu = false;
            etape = null; journal = null; codeJeu = null;
            lu = 0; reste.Clear(); derniers.Clear();
            try { if (File.Exists(Relance)) File.Delete(Relance); } catch (IOException) { }
            AjouterConsole("— " + (q == Quoi.Jeu ? "Lancement : " + choisi.Court : "Shaders et pipelines") + " (" + DateTime.Now.ToString("HH:mm", Fr) + ") —");
            etapes.Clear(); etapesPile.Children.Clear();
            if (q == Quoi.Jeu) etapes.Add(new Etape("sauvegarde", "Sauvegarde des parties"));
            etapes.Add(new Etape("shaders", "Shaders du jeu"));
            etapes.Add(new Etape("pipelines", "Pipelines"));
            if (q == Quoi.Jeu) etapes.Add(new Etape("lancement", "Lancement"));
            foreach (var e in etapes) etapesPile.Children.Add(e.Vue);
            chTitre.Text = q == Quoi.Jeu ? "Préparation" : "Shaders et pipelines";
            chSous.Text = q == Quoi.Jeu ? choisi.Court + " · " + choisi.Generation.ToLower(Fr) : "Traduction des shaders du jeu, puis les pipelines des parties précédentes.";
            chDetail.Text = "";
            chTemps.Text = "";
            annuler.Visibility = Visibility.Visible;
            Indetermine();

            var arguments = q == Quoi.Jeu
                ? "-Mode " + choisi.Id + " -Gui" + (avecDlss == true ? " -GetDlss" : "")
                : "-Shaders -NoBackup -Gui";
            try
            {
                Directory.CreateDirectory(donnees);
                if (File.Exists(sortie)) File.Delete(sortie);
                var ligne = "/d /s /c \"\"" + PowerShell() + "\" -NoProfile -ExecutionPolicy Bypass -File \"" + script + "\" "
                    + arguments + " > \"" + sortie + "\" 2>&1\"";
                var si = new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "cmd.exe"), ligne)
                {
                    UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = depot,
                };
                if (q == Quoi.Jeu) PreparerEnLigne(si);
                proc = Process.Start(si);
            }
            catch (Exception e)
            {
                proc = null;
                Message("Le lancement n'a pas pu commencer", e.Message, false);
                return;
            }
            debutEtape = DateTime.Now;
            minuterie.Interval = TimeSpan.FromMilliseconds(200);
            minuterie.Start();
            Basculer(chargement, menu);
            barre.Visibility = Visibility.Collapsed;
            Lueur(true);
        }

        void Annuler()
        {
            if (proc == null || annule) return;
            annule = true;
            chTitre.Text = "Annulation…";
            try
            {
                using (Process.Start(new ProcessStartInfo("taskkill", "/T /F /PID " + proc.Id) { UseShellExecute = false, CreateNoWindow = true })) { }
            }
            catch (Exception) { }
        }

        void Tic()
        {
            Lire();
            if (proc == null) return;
            if (!enJeu && !annule) chTemps.Text = Duree(DateTime.Now - debutEtape);
            if (etape == "lancement" && !jeuVu && !annule && JeuOuvert(true)) JeuLa();
            if (jeuVu) IconeAuJeu();
            if (proc.HasExited) Fin();
        }

        // La fenêtre du jeu est là : le lanceur se fait petit.
        void JeuLa()
        {
            jeuVu = enJeu = true;
            Lueur(false);
            Passer("fin");
            chTitre.Text = "Bon jeu !";
            chSous.Text = "Le lanceur se réduit pendant la partie et revient quand tu quittes le jeu.";
            chDetail.Text = "";
            chTemps.Text = "";
            Plein(1);
            annuler.Visibility = Visibility.Collapsed;
            minuterie.Interval = TimeSpan.FromSeconds(1);
            var t = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1.5) };
            t.Tick += delegate { t.Stop(); if (enJeu) WindowState = WindowState.Minimized; };
            t.Start();
        }

        void Fin()
        {
            // Relancé par le menu F1 : un autre victory.exe a pris la suite, on l'attend.
            if (jeuVu && !annule && JeuOuvert(false)) return;
            Lire();
            int code;
            try { code = proc.ExitCode; } catch (InvalidOperationException) { code = -1; }
            proc.Dispose();
            proc = null;
            minuterie.Stop();
            bool etaitEnJeu = jeuVu;
            enJeu = false;
            // « Enregistrer et relancer » du menu F1 : le jeu a laissé ce fichier ; on le relance d'ici.
            bool relancer = !annule && quoi == Quoi.Jeu && File.Exists(Relance);
            try { if (File.Exists(Relance)) File.Delete(Relance); } catch (IOException) { }
            if (relancer)
            {
                AjouterConsole("— Relance demandée par le menu F1 —");
                if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
                Demarrer(Quoi.Jeu, false);
                if (proc != null) { Toast("Relance du jeu avec les réglages enregistrés…"); return; }
            }
            Revenir();
            if (annule) Toast(quoi == Quoi.Jeu ? "Lancement annulé." : "Annulé : les shaders reprendront au prochain lancement.");
            else if (quoi == Quoi.Shaders && code == 0) Toast("Shaders et pipelines prêts.");
            else if (etaitEnJeu && !Plantage()) Toast("Partie terminée.");
            else
            {
                var titre = etaitEnJeu ? "Le jeu s'est arrêté sur une erreur" : "Le lancement s'est arrêté";
                var texte = (codeJeu.HasValue ? "Code de sortie du jeu : " + codeJeu.Value + "\n\n" : "") + Derniers();
                if (journal != null && File.Exists(journal))
                {
                    var j = journal;
                    Demander(titre, texte, true,
                        new Choix("Ouvrir le journal", () => Ouvrir(j), false),
                        new Choix("Fermer", null, true));
                }
                else Message(titre, texte, true);
            }
        }

        // Un vrai plantage : une panique de Rust (101) ou une exception de Windows (0xC…), pas une fin de partie.
        bool Plantage()
        {
            if (!codeJeu.HasValue) return false;
            int c = codeJeu.Value;
            return c == 101 || (c & 0xC0000000) == 0xC0000000;
        }

        void Revenir()
        {
            if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
            if (!capture)
            {
                Activate();
                Topmost = true; Topmost = false;
            }
            Basculer(menu, chargement);
            barre.Visibility = Visibility.Visible;
            Lueur(false);
            Rafraichir();
        }

        string Derniers()
        {
            var l = derniers.Where(x => !x.StartsWith("@@")).ToList();
            return l.Count == 0 ? "(aucune sortie)" : string.Join("\n", l.Skip(Math.Max(0, l.Count - 30)));
        }

        static void Ouvrir(string fichier)
        {
            try { using (Process.Start(new ProcessStartInfo(fichier) { UseShellExecute = true })) { } } catch (Exception) { }
        }

        // Les nouvelles lignes du fichier de sortie.
        void Lire()
        {
            byte[] neuf;
            try
            {
                if (!File.Exists(sortie)) return;
                using (var f = new FileStream(sortie, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    if (f.Length < lu) lu = 0;
                    if (f.Length == lu) return;
                    f.Seek(lu, SeekOrigin.Begin);
                    neuf = new byte[f.Length - lu];
                    int n = 0, r;
                    while (n < neuf.Length && (r = f.Read(neuf, n, neuf.Length - n)) > 0) n += r;
                    lu += n;
                    if (n < neuf.Length) Array.Resize(ref neuf, n);
                }
            }
            catch (IOException) { return; }
            catch (UnauthorizedAccessException) { return; }
            // Coup\u00E9 au dernier retour \u00E0 la ligne (jamais au milieu d'un caract\u00E8re UTF-8 : ses octets suivants
            // ne valent jamais \n ni \r) ; la fin sans retour attend le tour suivant.
            var tout = new byte[reste.Count + neuf.Length];
            reste.CopyTo(tout);
            Buffer.BlockCopy(neuf, 0, tout, reste.Count, neuf.Length);
            reste.Clear();
            int fin = Array.FindLastIndex(tout, b => b == (byte)'\n' || b == (byte)'\r');
            if (fin < 0) { reste.AddRange(tout); return; }
            for (int i = fin + 1; i < tout.Length; i++) reste.Add(tout[i]);
            foreach (var l in Encoding.UTF8.GetString(tout, 0, fin).Split('\r', '\n'))
            {
                var ligne = l.Trim('\uFEFF', ' ', '\t');
                if (ligne.Length > 0) Ligne(ligne);
            }
        }

        void Ligne(string l)
        {
            AjouterConsole(l);
            derniers.Enqueue(l);
            while (derniers.Count > 80) derniers.Dequeue();
            Match m;
            if (l.StartsWith("@@etape ")) { Passer(l.Substring(8).Trim()); return; }
            if (l.StartsWith("@@fin"))
            {
                int c;
                if (int.TryParse(l.Substring(5).Trim(), out c)) codeJeu = c;
                return;
            }
            if (l.StartsWith("Log: ")) { journal = l.Substring(5).Trim(); return; }
            if ((m = Regex.Match(l, @"^(\d+) shaders in the cache, (\d+) do not translate")).Success)
            {
                shadersTotal = int.Parse(m.Groups[1].Value);
                EcrireMemoire();
                Plein(1);
                chDetail.Text = Nombre(shadersTotal) + " shaders prêts";
                return;
            }
            if ((m = Regex.Match(l, @"^(\d+) shaders in the cache")).Success)
            {
                int n = int.Parse(m.Groups[1].Value);
                chDetail.Text = Nombre(n) + " shaders traduits" + (shadersTotal > 0 ? " sur environ " + Nombre(shadersTotal) : "");
                if (shadersTotal > 0) Plein(Math.Min(0.99, n / (double)shadersTotal));
                return;
            }
            if ((m = Regex.Match(l, @"^(\d+) pipelines known, (\d+) made before .*; (\d+) to make")).Success)
            {
                int total = int.Parse(m.Groups[3].Value);
                // victory warm ne dit où il en est que toutes les 1 000 : la barre reste animée jusque-là.
                if (total == 0) { chDetail.Text = "Toutes prêtes"; Plein(1); }
                else { chDetail.Text = Nombre(total) + " pipelines à faire"; Indetermine(); }
                return;
            }
            if ((m = Regex.Match(l, @"^(\d+) of (\d+), (\d+) s$")).Success)
            {
                int n = int.Parse(m.Groups[1].Value), total = int.Parse(m.Groups[2].Value);
                chDetail.Text = Nombre(n) + " / " + Nombre(total) + " pipelines";
                if (total > 0) Plein(Math.Min(1, n / (double)total));
                return;
            }
            if ((m = Regex.Match(l, @"^(\d+) made in (\d+) s")).Success)
            {
                chDetail.Text = Nombre(int.Parse(m.Groups[1].Value)) + " pipelines faites";
                Plein(1);
                return;
            }
            if ((m = Regex.Match(l, @"sauvegard.*\((\d+) fichiers\)")).Success)
            {
                chDetail.Text = m.Groups[1].Value + " fichiers de sauvegarde copiés et vérifiés";
                Plein(1);
            }
        }

        // Une étape commence : celles d'avant sont faites (ou sautées, si elles n'ont pas eu lieu).
        void Passer(string cle)
        {
            etape = cle;
            int ici = etapes.FindIndex(e => e.Cle == cle);
            if (cle == "fin") ici = etapes.Count;
            if (ici >= 0)
            {
                for (int i = 0; i < ici; i++)
                {
                    if (etapes[i].Etat == "active") etapes[i].Faite();
                    else if (etapes[i].Etat == "attente") etapes[i].Sautee(etapes[i].Cle == "shaders" ? "déjà prêts" : "");
                }
                if (ici < etapes.Count) etapes[ici].Active();
            }
            debutEtape = DateTime.Now;
            chDetail.Text = "";
            switch (cle)
            {
                case "sauvegarde":
                    chTitre.Text = "Sauvegarde des parties";
                    chSous.Text = "Une copie vérifiée de tes parties avant de jouer (les 5 dernières sont gardées).";
                    Indetermine();
                    break;
                case "dlss":
                    chTitre.Text = "Fichiers DLSS de NVIDIA";
                    chSous.Text = "Téléchargement depuis le GitHub de NVIDIA (environ 70 Mo).";
                    Indetermine();
                    break;
                case "compilation":
                    chTitre.Text = "Compilation de la couche";
                    chSous.Text = "La première fois seulement : quelques minutes.";
                    Indetermine();
                    break;
                case "shaders":
                    chTitre.Text = "Traduction des shaders du jeu";
                    chSous.Text = "Une fois après chaque compilation de la couche : quelques minutes, pour ne pas saccader en jouant.";
                    if (shadersTotal > 0) Plein(0); else Indetermine();
                    break;
                case "pipelines":
                    chTitre.Text = "Préparation des pipelines";
                    chSous.Text = "Celles des parties précédentes que le pilote n'a pas encore faites (quelques secondes d'habitude).";
                    Indetermine();
                    break;
                case "lancement":
                    chTitre.Text = "Lancement du jeu";
                    chSous.Text = "La fenêtre du jeu va s'ouvrir.";
                    Indetermine();
                    break;
            }
        }

        void Indetermine()
        {
            chPourcent.Text = "";
            remplissage.BeginAnimation(FrameworkElement.WidthProperty, null);
            remplissage.Width = Utile * 0.24;
            if (capture) return;
            var a = new DoubleAnimation(-Utile * 0.24, Utile, TimeSpan.FromMilliseconds(1600))
            {
                RepeatBehavior = RepeatBehavior.Forever,
                EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
            };
            glisse.BeginAnimation(TranslateTransform.XProperty, a);
        }

        void Plein(double part)
        {
            glisse.BeginAnimation(TranslateTransform.XProperty, null);
            glisse.X = 0;
            chPourcent.Text = ((int)Math.Round(part * 100)).ToString(CultureInfo.InvariantCulture) + "\u202F%";
            if (capture)
            {
                remplissage.BeginAnimation(FrameworkElement.WidthProperty, null);
                remplissage.Width = Utile * part;
                return;
            }
            var a = new DoubleAnimation(Utile * part, TimeSpan.FromMilliseconds(300)) { EasingFunction = new QuadraticEase() };
            remplissage.BeginAnimation(FrameworkElement.WidthProperty, a);
        }

        static string Nombre(int n) { return n.ToString("N0", Fr); }

        static string Duree(TimeSpan t)
        {
            return ((int)t.TotalMinutes).ToString(CultureInfo.InvariantCulture) + ":" + t.Seconds.ToString("00", CultureInfo.InvariantCulture);
        }

        void Fermeture(object s, CancelEventArgs e)
        {
            if (proc == null || jeuVu || annule || forcer) return;
            e.Cancel = true;
            Demander("La préparation est en cours", "Fermer le lanceur maintenant l'arrête : le jeu ne se lancera pas.", false,
                new Choix("Arrêter et fermer", () => { Annuler(); forcer = true; Close(); }, true),
                new Choix("Continuer", null, false));
        }

        // ---------------------------------------------------------------------------------------------------
        // Messages, petits avis, fondus.

        void Message(string titre, string texte, bool mono)
        {
            Demander(titre, texte, mono, new Choix("Fermer", null, true));
        }

        void Demander(string titre, string texte, bool mono, params Choix[] choix)
        {
            vTitre.Text = titre;
            vTexte.Text = texte;
            vTexte.FontFamily = mono ? Th.Mono : Th.Texte;
            vTexte.FontSize = mono ? 13 : 14.5;
            vBoutons.Children.Clear();
            vEchap = choix.FirstOrDefault(c => !c.Principal) ?? choix.FirstOrDefault();
            foreach (var c in choix)
            {
                var b = Bouton.DeMessage(c.Texte, c.Principal);
                var cc = c;
                b.Clic += () => Repondre(cc);
                vBoutons.Children.Add(b);
            }
            voileOuvert = true;
            Basculer(voile, null);
        }

        void Repondre(Choix c)
        {
            voileOuvert = false;
            Basculer(null, voile);
            if (c.Action != null) c.Action();
        }

        void Toast(string texte)
        {
            toastTexte.Text = texte;
            var a = new DoubleAnimationUsingKeyFrames();
            a.KeyFrames.Add(new LinearDoubleKeyFrame(1, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(200))));
            a.KeyFrames.Add(new LinearDoubleKeyFrame(1, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(4200))));
            a.KeyFrames.Add(new LinearDoubleKeyFrame(0, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(4700))));
            toast.BeginAnimation(UIElement.OpacityProperty, a);
        }

        void Basculer(UIElement montrer, UIElement cacher)
        {
            var duree = TimeSpan.FromMilliseconds(capture ? 0 : 220);
            if (cacher != null && cacher.Visibility == Visibility.Visible)
            {
                var c = cacher;
                var a = new DoubleAnimation(0, duree);
                a.Completed += delegate { if (c.Opacity == 0) c.Visibility = Visibility.Collapsed; };
                c.BeginAnimation(UIElement.OpacityProperty, a);
                if (capture) { c.BeginAnimation(UIElement.OpacityProperty, null); c.Opacity = 0; c.Visibility = Visibility.Collapsed; }
            }
            if (montrer != null)
            {
                montrer.Visibility = Visibility.Visible;
                if (capture) { montrer.BeginAnimation(UIElement.OpacityProperty, null); montrer.Opacity = 1; }
                else montrer.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(1, duree));
            }
        }

        // ---------------------------------------------------------------------------------------------------
        // Ce que le lanceur retient : la dernière version choisie, le nombre de shaders.

        void LireMemoire()
        {
            try
            {
                if (!File.Exists(memoire)) return;
                foreach (var l in File.ReadAllLines(memoire))
                {
                    int i = l.IndexOf('=');
                    if (i < 0 || l.StartsWith("#")) continue;
                    var k = l.Substring(0, i).Trim();
                    var v = l.Substring(i + 1).Trim();
                    if (k == "mode") { var m = Mode.Tous.FirstOrDefault(x => x.Id == v); if (m != null) choisi = m; }
                    else if (k == "shaders") int.TryParse(v, out shadersTotal);
                }
            }
            catch (IOException) { }
        }

        void EcrireMemoire()
        {
            if (capture || cartes == null) return;
            try
            {
                Directory.CreateDirectory(donnees);
                var lignes = new List<string>
                {
                    "# Vyron.exe (launcher\\Lanceur.cs) : la dernière version choisie, le nombre de shaders de la dernière",
                    "# traduction, et le dépôt (noté par l'installateur, pour le lanceur installé hors du dépôt).",
                    "mode=" + choisi.Id,
                    "shaders=" + shadersTotal.ToString(CultureInfo.InvariantCulture),
                };
                if (depot != null) lignes.Add("depot=" + depot);
                File.WriteAllLines(memoire, lignes);
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }

        // ---------------------------------------------------------------------------------------------------
        // --capture : une image de la fenêtre dans un état donné, pour vérifier la mise en page.

        public bool Capturer(string fichier, string vue)
        {
            capture = true;
            if (vue == "chargement" || vue == "chargement2")
            {
                quoi = Quoi.Jeu;
                etapes.Clear(); etapesPile.Children.Clear();
                etapes.Add(new Etape("sauvegarde", "Sauvegarde des parties"));
                etapes.Add(new Etape("shaders", "Shaders du jeu"));
                etapes.Add(new Etape("pipelines", "Pipelines"));
                etapes.Add(new Etape("lancement", "Lancement"));
                foreach (var e in etapes) etapesPile.Children.Add(e.Vue);
                Basculer(chargement, menu);
                barre.Visibility = Visibility.Collapsed;
                Passer("sauvegarde");
                if (vue == "chargement")
                {
                    Passer("shaders");
                    shadersTotal = 18432;
                    Ligne("7000 shaders in the cache, 41 s");
                    chTemps.Text = "0:41";
                }
                else
                {
                    Passer("pipelines");
                    Ligne("9120 pipelines known, 8800 made before (x), 0 bad; 320 to make, 10 processes");
                    Ligne("200 of 320, 6 s");
                    chTemps.Text = "0:06";
                }
            }
            else if (vue == "console") MontrerConsole();
            else if (vue == "image") MontrerReglages();
            else if (vue == "compte" || vue == "serveurs") CapturerEnLigne(vue);
            else if (vue == "message")
            {
                Message("Ce qui est prêt", "dépôt    : C:\\...\\victory-DLSS4\njeu      : C:\\...\\game_scarlett_master.exe\nDLSS     : présent\nHAGS     : activé", true);
            }
            surface.Measure(new Size(L, H));
            surface.Arrange(new Rect(0, 0, L, H));
            surface.UpdateLayout();
            var rtb = new RenderTargetBitmap((int)L, (int)H, 96, 96, PixelFormats.Pbgra32);
            rtb.Render(surface);
            var enc = new PngBitmapEncoder();
            enc.Frames.Add(BitmapFrame.Create(rtb));
            using (var f = File.Create(fichier)) enc.Save(f);
            return true;
        }
    }
}
