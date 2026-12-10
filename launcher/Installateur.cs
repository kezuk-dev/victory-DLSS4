// Installer Vyron.exe : installe le lanceur Vyron (Vyron.exe, mis dans cet exe par construire.ps1) pour cet
// utilisateur, sans droits d'administrateur : %LOCALAPPDATA%\Programs\Vyron, un raccourci sur le Bureau et dans
// le menu Démarrer, une entrée dans les applications installées de Windows (désinstallée par « Désinstaller.exe »,
// une copie de cet exe). Le jeu, la couche (victory-DLSS4), les parties et les réglages restent où ils sont : rien
// n'y est copié ni touché, à part la ligne depot= de %LOCALAPPDATA%\victory\lanceur.txt, qui dit au lanceur
// installé où est le dépôt. L'installation d'avant le nom de Vyron (« GTA VI » : Programs\GTA VI, GTA VI.lnk) est
// retirée au passage.
//
//   "Installer Vyron.exe"                    la fenêtre d'installation (ou de mise à jour)
//   "Installer Vyron.exe" --desinstaller     la fenêtre de désinstallation (ce que Windows lance)
//   ... --essai <dossier>                    tout dans ce dossier (Programs, Bureau, Menu, registre.txt, lanceur.txt)
//   ... --auto                               sans fenêtre, avec les choix par défaut (code 0 si tout s'est fait)
//   ... --capture fichier.png [accueil|progression|fini|desinstaller]   une image de la fenêtre, sans l'ouvrir
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using Microsoft.Win32;
using Rectangle = System.Windows.Shapes.Rectangle;

[assembly: AssemblyTitle("Installer Vyron")]
[assembly: AssemblyDescription("Installe le lanceur Vyron de victory-DLSS4")]
[assembly: AssemblyProduct("Vyron")]
[assembly: AssemblyVersion("2.0.0.0")]

namespace VictoryLanceur
{
    static class Program
    {
        [STAThread]
        static int Main(string[] args)
        {
            bool desinstaller = false, auto = false;
            string essai = null, capture = null, vue = "accueil";
            for (int i = 0; i < args.Length; i++)
            {
                if (args[i] == "--desinstaller") desinstaller = true;
                else if (args[i] == "--auto") auto = true;
                else if (args[i] == "--essai" && i + 1 < args.Length) essai = Path.GetFullPath(args[++i]);
                else if (args[i] == "--capture" && i + 1 < args.Length)
                {
                    capture = args[++i];
                    if (i + 1 < args.Length && !args[i + 1].StartsWith("--")) vue = args[++i];
                }
            }
            var cibles = new Cibles(essai);
            if (auto) return Installation.Auto(cibles, desinstaller);
            var app = new Application();
            if (capture != null) return new Fenetre(cibles, desinstaller || vue == "desinstaller", true).Capturer(capture, vue) ? 0 : 1;
            return app.Run(new Fenetre(cibles, desinstaller, false));
        }
    }

    // Où tout va : pour de vrai, ou dans un dossier d'essai.
    sealed class Cibles
    {
        public const string Cle = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\Vyron";
        // L'installation d'avant le nom de Vyron (« GTA VI », jusqu'au 10 décembre 2026).
        public const string AncienneCle = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\VIctory-Fusion-GTA6";
        public readonly string Essai, Bureau, Menu, Memoire, AncienDossier;
        public string Dossier;

        public Cibles(string essai)
        {
            Essai = essai;
            var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            if (essai == null)
            {
                Bureau = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
                Menu = Environment.GetFolderPath(Environment.SpecialFolder.Programs);
                Memoire = Path.Combine(local, @"victory\lanceur.txt");
            }
            else
            {
                Bureau = Path.Combine(essai, "Bureau");
                Menu = Path.Combine(essai, "Menu");
                Memoire = Path.Combine(essai, "lanceur.txt");
            }
            Dossier = InscritA(Cle) ?? Path.Combine(essai ?? local, @"Programs\Vyron");
            AncienDossier = InscritA(AncienneCle) ?? Path.Combine(essai ?? local, @"Programs\GTA VI");
        }

        public string Lanceur { get { return Path.Combine(Dossier, "Vyron.exe"); } }
        public string Desinstalleur { get { return Path.Combine(Dossier, "Désinstaller.exe"); } }
        public string RaccourciBureau { get { return Path.Combine(Bureau, "Vyron.lnk"); } }
        public string RaccourciMenu { get { return Path.Combine(Menu, "Vyron.lnk"); } }
        public bool Installe { get { return File.Exists(Lanceur) || LireInscription(Cle) != null; } }
        public string AncienLanceur { get { return Path.Combine(AncienDossier, "GTA VI.exe"); } }
        public string AncienRaccourciBureau { get { return Path.Combine(Bureau, "GTA VI.lnk"); } }
        public string AncienRaccourciMenu { get { return Path.Combine(Menu, "GTA VI.lnk"); } }
        public bool AncienInstalle
        {
            get { return File.Exists(AncienLanceur) || LireInscription(AncienneCle) != null || File.Exists(AncienRaccourciBureau) || File.Exists(AncienRaccourciMenu); }
        }
        string FichierRegistre(string cle) { return Path.Combine(Essai, cle == Cle ? "registre.txt" : "registre-gta-vi.txt"); }

        // Une entrée des applications installées (HKCU, ou registre*.txt pour un essai) ; null si absente.
        public Dictionary<string, string> LireInscription(string cle)
        {
            try
            {
                if (Essai != null)
                {
                    if (!File.Exists(FichierRegistre(cle))) return null;
                    return File.ReadAllLines(FichierRegistre(cle)).Where(l => l.Contains("="))
                        .ToDictionary(l => l.Substring(0, l.IndexOf('=')), l => l.Substring(l.IndexOf('=') + 1));
                }
                using (var k = Registry.CurrentUser.OpenSubKey(cle))
                {
                    if (k == null) return null;
                    return k.GetValueNames().ToDictionary(n => n, n => Convert.ToString(k.GetValue(n), CultureInfo.InvariantCulture));
                }
            }
            catch (Exception) { return null; }
        }

        public void Inscrire(Dictionary<string, object> valeurs)
        {
            if (Essai != null)
            {
                Directory.CreateDirectory(Essai);
                File.WriteAllLines(FichierRegistre(Cle), valeurs.Select(kv => kv.Key + "=" + Convert.ToString(kv.Value, CultureInfo.InvariantCulture)));
                return;
            }
            using (var k = Registry.CurrentUser.CreateSubKey(Cle))
                foreach (var kv in valeurs) k.SetValue(kv.Key, kv.Value);
        }

        public void Desinscrire(string cle)
        {
            if (Essai != null) { if (File.Exists(FichierRegistre(cle))) File.Delete(FichierRegistre(cle)); return; }
            Registry.CurrentUser.DeleteSubKeyTree(cle, false);
        }

        string InscritA(string cle)
        {
            var v = LireInscription(cle);
            string d;
            return v != null && v.TryGetValue("InstallLocation", out d) && d.Length > 0 ? d : null;
        }
    }

    // Ce que l'installation fait, étape par étape (la fenêtre les montre, --auto les enchaîne).
    static class Installation
    {
        static string Moi { get { return Assembly.GetExecutingAssembly().Location; } }

        static bool Meme(string a, string b)
        {
            return string.Equals(Path.GetFullPath(a), Path.GetFullPath(b), StringComparison.OrdinalIgnoreCase);
        }

        // Le dépôt : un dossier au-dessus de cet exe ; sinon celui que le lanceur a noté (sinon « Choisir le dossier »).
        public static string TrouverDepot(Cibles c)
        {
            for (var d = new DirectoryInfo(Path.GetDirectoryName(Moi)); d != null; d = d.Parent)
                if (EstUnDepot(d.FullName)) return d.FullName;
            foreach (var memoire in new[] { c.Memoire, Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"victory\lanceur.txt") })
            {
                try
                {
                    if (!File.Exists(memoire)) continue;
                    foreach (var l in File.ReadAllLines(memoire))
                        if (l.StartsWith("depot=") && EstUnDepot(l.Substring(6).Trim())) return l.Substring(6).Trim();
                }
                catch (IOException) { }
            }
            return null;
        }

        public static bool EstUnDepot(string dossier)
        {
            try { return File.Exists(Path.Combine(dossier, @"scripts\play-fusion.ps1")); }
            catch (ArgumentException) { return false; }
        }

        // Le lanceur installé (ou l'ancien, GTA VI) est ouvert : son fichier ne peut pas être remplacé ni effacé.
        // Celui du dépôt ne gêne pas.
        public static bool LanceurOuvert(Cibles c)
        {
            return Ouvert("Vyron", c.Lanceur) || Ouvert("GTA VI", c.AncienLanceur);
        }

        static bool Ouvert(string nom, string exe)
        {
            bool oui = false;
            foreach (var p in Process.GetProcessesByName(nom))
            {
                try { if (Meme(p.MainModule.FileName, exe)) oui = true; }
                catch (Exception) { oui = true; }   // pas lisible : prudence
                finally { p.Dispose(); }
            }
            return oui;
        }

        // 1. Le lanceur et le désinstalleur. Le lanceur prend la date de cet installateur : celui du dépôt, construit
        // juste avant, n'est pas « plus récent » ; reconstruit plus tard, il le sera et le lanceur installé lui
        // passera la main.
        public static void Copier(Cibles c)
        {
            byte[] octets;
            using (var flux = Assembly.GetExecutingAssembly().GetManifestResourceStream("VictoryLanceur.lanceur.exe"))
            {
                if (flux == null) throw new InvalidOperationException("Le lanceur n'est pas dans cet installateur : refais-le avec launcher\\construire.ps1.");
                var m = new MemoryStream();
                flux.CopyTo(m);
                octets = m.ToArray();
            }
            Directory.CreateDirectory(c.Dossier);
            File.WriteAllBytes(c.Lanceur, octets);
            File.SetLastWriteTimeUtc(c.Lanceur, File.GetLastWriteTimeUtc(Moi));
            if (!Meme(Moi, c.Desinstalleur)) File.Copy(Moi, c.Desinstalleur, true);
        }

        // 2. Les raccourcis voulus ; ceux qui ne le sont plus (et mènent ici) sont retirés.
        public static void Raccourcis(Cibles c, bool bureau, bool menu)
        {
            if (bureau) Raccourci(c.RaccourciBureau, c); else Retirer(c.RaccourciBureau, c.Dossier);
            if (menu) Raccourci(c.RaccourciMenu, c); else Retirer(c.RaccourciMenu, c.Dossier);
        }

        static void Raccourci(string lnk, Cibles c)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(lnk));
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            try
            {
                dynamic r = shell.CreateShortcut(lnk);
                r.TargetPath = c.Lanceur;
                r.WorkingDirectory = c.Dossier;
                r.IconLocation = c.Lanceur + ",0";
                r.Description = "Vyron, le lanceur de victory-DLSS4";
                r.Save();
                Marshal.FinalReleaseComObject(r);
            }
            finally { Marshal.FinalReleaseComObject(shell); }
        }

        public static string Cible(string lnk)
        {
            if (!File.Exists(lnk)) return null;
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
            try
            {
                dynamic r = shell.CreateShortcut(lnk);
                string cible = r.TargetPath;
                Marshal.FinalReleaseComObject(r);
                return cible;
            }
            finally { Marshal.FinalReleaseComObject(shell); }
        }

        static void Retirer(string lnk, string dossier)
        {
            var cible = Cible(lnk);
            if (cible != null && cible.StartsWith(dossier.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase)) File.Delete(lnk);
        }

        // 3. L'entrée dans les applications installées, et le dépôt noté pour le lanceur.
        public static void Inscrire(Cibles c, string depot)
        {
            long octets = new[] { c.Lanceur, c.Desinstalleur }.Where(File.Exists).Sum(f => new FileInfo(f).Length);
            c.Inscrire(new Dictionary<string, object>
            {
                { "DisplayName", "Vyron" },
                { "DisplayIcon", c.Lanceur + ",0" },
                { "DisplayVersion", "2.0" },
                { "Publisher", "Vyron" },
                { "InstallLocation", c.Dossier },
                { "UninstallString", "\"" + c.Desinstalleur + "\" --desinstaller" },
                { "QuietUninstallString", "\"" + c.Desinstalleur + "\" --desinstaller --auto" },
                { "InstallDate", DateTime.Now.ToString("yyyyMMdd", CultureInfo.InvariantCulture) },
                { "EstimatedSize", (int)(octets / 1024) },
                { "NoModify", 1 },
                { "NoRepair", 1 },
            });
            if (depot == null) return;
            var lignes = File.Exists(c.Memoire)
                ? File.ReadAllLines(c.Memoire).Where(l => !l.StartsWith("depot=")).ToList()
                : new List<string> { "# Vyron.exe (launcher\\Lanceur.cs) : la dernière version choisie, le dépôt (noté par l'installateur)." };
            lignes.Add("depot=" + depot);
            Directory.CreateDirectory(Path.GetDirectoryName(c.Memoire));
            File.WriteAllLines(c.Memoire, lignes);
        }

        // 4. L'installation d'avant le nom de Vyron (« GTA VI ») : ses raccourcis (ceux qui mènent à son dossier), son
        // entrée, son lanceur et son désinstalleur, et son dossier s'il est vide ensuite. Rien d'autre n'y est touché.
        public static void RetirerAncien(Cibles c)
        {
            if (!c.AncienInstalle) return;
            Retirer(c.AncienRaccourciBureau, c.AncienDossier);
            Retirer(c.AncienRaccourciMenu, c.AncienDossier);
            c.Desinscrire(Cibles.AncienneCle);
            if (Meme(c.AncienDossier, c.Dossier)) return;
            foreach (var f in new[] { c.AncienLanceur, Path.Combine(c.AncienDossier, "Désinstaller.exe") })
                if (File.Exists(f) && !Meme(f, Moi)) File.Delete(f);
            try { if (Directory.Exists(c.AncienDossier)) Directory.Delete(c.AncienDossier); } catch (IOException) { }   // vide seulement
        }

        // La désinstallation. Vrai : cet exe est le désinstalleur du dossier, qui sera effacé après sa fermeture.
        public static bool Desinstaller(Cibles c)
        {
            Retirer(c.RaccourciBureau, c.Dossier);
            Retirer(c.RaccourciMenu, c.Dossier);
            c.Desinscrire(Cibles.Cle);
            if (File.Exists(c.Lanceur)) File.Delete(c.Lanceur);
            if (File.Exists(c.Desinstalleur) && Meme(Moi, c.Desinstalleur)) return true;
            if (File.Exists(c.Desinstalleur)) File.Delete(c.Desinstalleur);
            try { if (Directory.Exists(c.Dossier)) Directory.Delete(c.Dossier); } catch (IOException) { }   // vide seulement
            return false;
        }

        // Le désinstalleur et son dossier, effacés deux secondes après la fin de ce processus (le dossier seulement
        // s'il est vide : rien d'autre n'y est jamais effacé).
        public static void EffacerApres(Cibles c)
        {
            var ligne = "/d /c ping 127.0.0.1 -n 3 >nul & del /f /q \"" + c.Desinstalleur + "\" & rmdir \"" + c.Dossier + "\"";
            var si = new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "cmd.exe"), ligne)
            {
                UseShellExecute = false, CreateNoWindow = true, WorkingDirectory = Path.GetTempPath(),
            };
            using (Process.Start(si)) { }
        }

        // --auto : tout, sans fenêtre (Bureau et menu Démarrer). Les erreurs vont dans installation.txt (essai) ou
        // %TEMP%\installer-vyron.txt.
        public static int Auto(Cibles c, bool desinstaller)
        {
            var journal = c.Essai != null ? Path.Combine(c.Essai, "installation.txt") : Path.Combine(Path.GetTempPath(), "installer-vyron.txt");
            try
            {
                if (LanceurOuvert(c)) throw new InvalidOperationException("Le lanceur installé est ouvert : ferme-le d'abord.");
                if (desinstaller)
                {
                    if (Desinstaller(c)) EffacerApres(c);
                }
                else
                {
                    Copier(c);
                    Raccourcis(c, true, true);
                    Inscrire(c, TrouverDepot(c));
                    RetirerAncien(c);
                }
                File.WriteAllText(journal, (desinstaller ? "désinstallé" : "installé") + " : " + c.Dossier + Environment.NewLine);
                return 0;
            }
            catch (Exception e)
            {
                try { File.WriteAllText(journal, "échec : " + e.Message + Environment.NewLine); } catch (Exception) { }
                return 1;
            }
        }
    }

    // Une case à cocher dessinée.
    sealed class Case : StackPanel
    {
        readonly Border boite;
        readonly TextBlock coche;
        bool oui;

        public Case(string texte, bool oui)
        {
            Orientation = Orientation.Horizontal;
            Margin = new Thickness(0, 0, 0, 10);
            Cursor = Cursors.Hand;
            Background = Brushes.Transparent;
            coche = Th.Icone("\uE73E", 11, Th.Blanc);
            coche.HorizontalAlignment = HorizontalAlignment.Center;
            boite = new Border { Width = 18, Height = 18, CornerRadius = new CornerRadius(5), BorderThickness = new Thickness(1.5), Child = coche };
            var t = Th.T(texte, 13.5, Th.Blanc, FontWeights.Normal);
            t.Margin = new Thickness(10, 0, 0, 1);
            Children.Add(boite);
            Children.Add(t);
            MouseLeftButtonDown += (s, e) => { e.Handled = true; Oui = !Oui; };
            Oui = oui;
        }

        public bool Oui
        {
            get { return oui; }
            set
            {
                oui = value;
                boite.Background = oui ? Th.Accent : Brushes.Transparent;
                boite.BorderBrush = oui ? Brushes.Transparent : Th.Pale;
                coche.Visibility = oui ? Visibility.Visible : Visibility.Hidden;
            }
        }
    }

    sealed class Fenetre : Window
    {
        // Dessinée en 960 x 600 : le V de Vyron à gauche (jusqu'à Trait), le contenu à droite (à partir de Gauche).
        const double L = 960, H = 600, Trait = 470, Gauche = 520;
        static readonly CultureInfo Fr = new CultureInfo("fr-FR");
        static readonly Brush Jaune = Th.Jaune, Rouge = Th.Rouge;

        readonly Cibles cibles;
        readonly bool desinstaller, capture;
        readonly Grid surface = new Grid();
        string depot;
        bool effacerApres, occupe;

        Grid accueil, travail, fini;
        StackPanel verifsPile, fBoutons, etapesPile;
        Case caseBureau, caseMenu;
        TextBlock dossierTexte, tTitre, tDetail, fTitre, fSous;
        Bouton principal;
        Border remplissage;
        readonly List<Etape> etapes = new List<Etape>();

        [StructLayout(LayoutKind.Sequential)]
        sealed class EtatMemoire
        {
            public uint Taille = 64, Charge;
            public ulong Physique, PhysiqueLibre, Validable, ValidableLibre, Virtuelle, VirtuelleLibre, Etendue;
        }

        [DllImport("kernel32.dll")] static extern bool GlobalMemoryStatusEx([In, Out] EtatMemoire etat);

        public Fenetre(Cibles cibles, bool desinstaller, bool capture)
        {
            this.cibles = cibles;
            this.desinstaller = desinstaller;
            this.capture = capture;
            depot = Installation.TrouverDepot(cibles);

            Title = desinstaller ? "Désinstaller Vyron" : "Installer Vyron";
            Icon = Th.IconeFenetre();
            WindowStyle = WindowStyle.None;
            ResizeMode = ResizeMode.CanMinimize;
            Background = Th.Fond;
            UseLayoutRounding = true;
            var zone = SystemParameters.WorkArea;
            double k = Math.Min(1.0, Math.Min(zone.Width * 0.9 / L, zone.Height * 0.9 / H));
            Width = Math.Round(L * k);
            Height = Math.Round(H * k);
            WindowStartupLocation = WindowStartupLocation.CenterScreen;

            surface.Width = L; surface.Height = H;
            surface.ClipToBounds = true;
            surface.Background = Th.Fond;
            TextOptions.SetTextFormattingMode(surface, TextFormattingMode.Ideal);
            Construire();
            if (!capture) Content = new Viewbox { Child = surface, Stretch = Stretch.Uniform };

            SourceInitialized += delegate
            {
                int arrondi = 2;
                try { Natif.DwmSetWindowAttribute(new WindowInteropHelper(this).Handle, 33, ref arrondi, 4); } catch { }
            };
            PreviewKeyDown += (s, e) =>
            {
                if (e.Key == Key.Escape && !occupe) Close();
                else if (e.Key == Key.Enter && accueil.Visibility == Visibility.Visible && principal.IsEnabled) Executer();
            };
            Closing += (s, e) => { if (occupe) e.Cancel = true; };
            Closed += delegate { if (effacerApres) try { Installation.EffacerApres(cibles); } catch (Exception) { } };
        }

        void Construire()
        {
            // À gauche, sur l'encre : le V de Vyron, sa lueur, et son nom dessous ; un trait le sépare du contenu.
            const double k = 2.6;
            double vx = (Trait - Marque.Largeur * k) / 2, vy = 150;
            var scene = new Canvas { Width = L, Height = H, IsHitTestVisible = false };
            var halo = Marque.Lueur(k, 38);
            halo.Opacity = 0.5;
            Canvas.SetLeft(halo, vx);
            Canvas.SetTop(halo, vy);
            scene.Children.Add(halo);
            var v = Marque.Dessin(k);
            Canvas.SetLeft(v, vx);
            Canvas.SetTop(v, vy);
            scene.Children.Add(v);
            var trait = new Rectangle
            {
                Width = 1, Height = H - 120,
                Fill = new LinearGradientBrush(new GradientStopCollection
                {
                    new GradientStop(Color.FromArgb(0, 255, 255, 255), 0),
                    new GradientStop(Color.FromArgb(40, 255, 255, 255), 0.5),
                    new GradientStop(Color.FromArgb(0, 255, 255, 255), 1),
                }, 90),
            };
            Canvas.SetLeft(trait, Trait);
            Canvas.SetTop(trait, 60);
            scene.Children.Add(trait);
            surface.Children.Add(scene);
            var nom = new StackPanel
            {
                Width = Trait, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, vy + Marque.Hauteur * k + 34, 0, 0), IsHitTestVisible = false,
            };
            var n = Th.D("Vyron", 46, Th.Blanc, FontWeights.SemiBold);
            n.HorizontalAlignment = HorizontalAlignment.Center;
            nom.Children.Add(n);
            var role = Th.T("Le lanceur de victory-DLSS4", 14, Th.Pale, FontWeights.Normal);
            role.HorizontalAlignment = HorizontalAlignment.Center;
            nom.Children.Add(role);
            surface.Children.Add(nom);

            var haut = new StackPanel
            {
                Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 12, 12, 0),
            };
            var reduire = Bouton.DeFenetre("\uE921", false);
            reduire.Clic += () => WindowState = WindowState.Minimized;
            var fermer = Bouton.DeFenetre("\uE8BB", true);
            fermer.Clic += () => { if (!occupe) Close(); };
            haut.Children.Add(reduire);
            haut.Children.Add(fermer);

            accueil = desinstaller ? AccueilDesinstaller() : AccueilInstaller();
            travail = Travail();
            fini = Fini();
            surface.Children.Add(accueil);
            surface.Children.Add(travail);
            surface.Children.Add(fini);
            surface.Children.Add(haut);

            surface.MouseLeftButtonDown += (s, e) =>
            {
                if (e.ButtonState != MouseButtonState.Pressed || capture) return;
                try { DragMove(); } catch (InvalidOperationException) { }
            };
        }

        // Une page : le contenu en haut à droite, les boutons en bas à droite.
        Grid Page(out StackPanel contenu, out StackPanel boutons)
        {
            var g = new Grid { Margin = new Thickness(Gauche, 52, 40, 30) };
            contenu = new StackPanel();
            boutons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Bottom };
            g.Children.Add(contenu);
            g.Children.Add(boutons);
            return g;
        }

        static TextBlock Section(string texte)
        {
            var t = Th.D(texte, 15, Th.Pale, FontWeights.SemiBold);
            t.Margin = new Thickness(0, 22, 0, 9);
            return t;
        }

        static TextBlock Paragraphe(string texte)
        {
            var t = Th.T(texte, 13.5, Th.Doux, FontWeights.Normal);
            t.TextWrapping = TextWrapping.Wrap;
            t.Margin = new Thickness(0, 6, 0, 0);
            t.LineHeight = 19;
            return t;
        }

        static Grid Ligne(string etat, string titre, string detail)
        {
            var g = new Grid { Margin = new Thickness(0, 0, 0, 7) };
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(24) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(132) });
            g.ColumnDefinitions.Add(new ColumnDefinition());
            var i = Th.Icone(etat == "ok" ? "\uE73E" : etat == "attention" ? "\uE7BA" : "\uE711", 12.5,
                etat == "ok" ? Th.Signal : etat == "attention" ? Jaune : Rouge);
            var t = Th.T(titre, 13, Th.Blanc, FontWeights.SemiBold);
            var d = Th.T(detail, 12.5, Th.Doux, FontWeights.Normal);
            d.TextTrimming = TextTrimming.CharacterEllipsis;
            d.ToolTip = detail;
            Grid.SetColumn(t, 1);
            Grid.SetColumn(d, 2);
            g.Children.Add(i);
            g.Children.Add(t);
            g.Children.Add(d);
            return g;
        }

        Grid AccueilInstaller()
        {
            StackPanel c, b;
            var g = Page(out c, out b);
            bool deja = cibles.Installe;
            var titre = Th.D(deja ? "Mettre à jour Vyron" : "Installer Vyron", 36, Th.Blanc, FontWeights.SemiBold);
            titre.Margin = new Thickness(0, 4, 0, 0);
            c.Children.Add(titre);
            c.Children.Add(Paragraphe("Le lanceur, ses raccourcis et son entrée dans les applications installées, pour toi seul et " +
                "sans droits d'administrateur. Le jeu, la couche et tes parties restent où ils sont." +
                (cibles.AncienInstalle ? " L'ancien lanceur, « GTA VI », est remplacé par Vyron." : "")));

            c.Children.Add(Section("Ce PC"));
            verifsPile = new StackPanel();
            c.Children.Add(verifsPile);

            c.Children.Add(Section("Options"));
            bool bureau = !deja || File.Exists(cibles.RaccourciBureau), menu = !deja || File.Exists(cibles.RaccourciMenu);
            caseBureau = new Case("Raccourci sur le Bureau", bureau);
            caseMenu = new Case("Raccourci dans le menu Démarrer", menu);
            c.Children.Add(caseBureau);
            c.Children.Add(caseMenu);
            var ld = new Grid { Margin = new Thickness(0, 2, 0, 0) };
            dossierTexte = Th.T("", 12, Th.Pale, FontWeights.Normal);
            dossierTexte.TextTrimming = TextTrimming.CharacterEllipsis;
            dossierTexte.Margin = new Thickness(0, 0, 80, 0);
            ld.Children.Add(dossierTexte);
            var modifier = Bouton.Lien("Modifier");
            modifier.HorizontalAlignment = HorizontalAlignment.Right;
            modifier.ToolTip = "Le dossier où va le lanceur (un sous-dossier « Vyron » y est fait)";
            modifier.Clic += ChoisirDossier;
            modifier.IsEnabled = !deja;
            ld.Children.Add(modifier);
            c.Children.Add(ld);

            if (deja)
            {
                var d = Bouton.DeMessage("Désinstaller", false);
                d.Clic += () => Executer(true);
                b.Children.Add(d);
            }
            var annuler = Bouton.DeMessage("Annuler", false);
            annuler.Clic += Close;
            b.Children.Add(annuler);
            principal = Bouton.DeMessage(deja ? "Mettre à jour" : "Installer", true);
            principal.MinWidth = 160;
            principal.Effect = new DropShadowEffect { Color = Th.C("#6F2BEF"), BlurRadius = 26, ShadowDepth = 0, Opacity = 0.55 };
            principal.Clic += () => Executer();
            b.Children.Add(principal);
            Verifier();
            return g;
        }

        Grid AccueilDesinstaller()
        {
            StackPanel c, b;
            var g = Page(out c, out b);
            var titre = Th.D("Désinstaller Vyron", 36, Th.Blanc, FontWeights.SemiBold);
            titre.Margin = new Thickness(0, 4, 0, 0);
            c.Children.Add(titre);
            c.Children.Add(Paragraphe("Retire le lanceur installé, ses raccourcis et son entrée dans les applications installées."));
            c.Children.Add(Section("Ce qui part"));
            c.Children.Add(Ligne("ok", "Le lanceur", Court(cibles.Dossier)));
            var r = new List<string>();
            if (File.Exists(cibles.RaccourciBureau)) r.Add("Bureau");
            if (File.Exists(cibles.RaccourciMenu)) r.Add("menu Démarrer");
            c.Children.Add(Ligne("ok", "Les raccourcis", r.Count > 0 ? string.Join(", ", r) : "aucun"));
            c.Children.Add(Ligne("ok", "L'entrée", "« Vyron » des applications installées"));
            c.Children.Add(Section("Ce qui reste"));
            c.Children.Add(Paragraphe("Le jeu, la couche victory-DLSS4, tes parties et tes réglages : rien n'y est touché. " +
                "Jouer.cmd et le Vyron.exe du dossier victory-DLSS4 marchent toujours."));
            var annuler = Bouton.DeMessage("Annuler", false);
            annuler.Clic += Close;
            b.Children.Add(annuler);
            principal = Bouton.DeMessage("Désinstaller", true);
            principal.MinWidth = 160;
            principal.Clic += () => Executer(true);
            b.Children.Add(principal);
            return g;
        }

        Grid Travail()
        {
            StackPanel c, b;
            var g = Page(out c, out b);
            g.Visibility = Visibility.Collapsed;
            g.Opacity = 0;
            tTitre = Th.D("", 36, Th.Blanc, FontWeights.SemiBold);
            tTitre.Margin = new Thickness(0, 4, 0, 0);
            c.Children.Add(tTitre);
            var piste = new Border
            {
                Height = 6, CornerRadius = new CornerRadius(3), Background = Th.B("#1FFFFFFF"),
                Margin = new Thickness(0, 26, 0, 0), ClipToBounds = true,
            };
            remplissage = new Border { CornerRadius = new CornerRadius(3), Background = Th.Accent, HorizontalAlignment = HorizontalAlignment.Left, Width = 0 };
            piste.Child = remplissage;
            c.Children.Add(piste);
            tDetail = Th.T("", 13, Th.Doux, FontWeights.Normal);
            tDetail.Margin = new Thickness(0, 9, 0, 0);
            c.Children.Add(tDetail);
            etapesPile = new StackPanel { Margin = new Thickness(0, 26, 0, 0) };
            c.Children.Add(etapesPile);
            return g;
        }

        Grid Fini()
        {
            StackPanel c;
            var g = Page(out c, out fBoutons);
            g.Visibility = Visibility.Collapsed;
            g.Opacity = 0;
            fTitre = Th.D("", 36, Th.Blanc, FontWeights.SemiBold);
            fTitre.Margin = new Thickness(0, 4, 0, 0);
            c.Children.Add(fTitre);
            fSous = Paragraphe("");
            c.Children.Add(fSous);
            return g;
        }

        // Ce PC : ce dont le lanceur a besoin, dit avant d'installer (rien de bloquant sauf le dépôt).
        void Verifier()
        {
            verifsPile.Children.Clear();
            dossierTexte.Text = "Dans " + Court(cibles.Dossier);
            dossierTexte.ToolTip = cibles.Dossier;
            if (depot == null)
            {
                var l = Ligne("non", "victory-DLSS4", "introuvable");
                var choisir = Bouton.Lien("Choisir le dossier");
                choisir.HorizontalAlignment = HorizontalAlignment.Right;
                choisir.Clic += ChoisirDepot;
                Grid.SetColumn(choisir, 2);
                l.Children.Add(choisir);
                verifsPile.Children.Add(l);
                principal_Actif(false);
                return;
            }
            principal_Actif(true);
            verifsPile.Children.Add(Ligne("ok", "victory-DLSS4", Court(depot)));
            var jeu = Jeu(depot);
            verifsPile.Children.Add(jeu != null ? Ligne("ok", "Jeu", "trouvé : " + Path.GetFileName(jeu.TrimEnd('\\'))) : Ligne("attention", "Jeu", "introuvable : game_dir dans victory.toml"));
            var couche = Path.Combine(depot, @"target\release\victory.exe");
            verifsPile.Children.Add(File.Exists(couche)
                ? Ligne("ok", "Couche", "compilée le " + File.GetLastWriteTime(couche).ToString("d MMMM 'à' HH:mm", Fr))
                : Ligne("attention", "Couche", "compilée au premier lancement (il faut Rust)"));
            verifsPile.Children.Add(File.Exists(Path.Combine(depot, @"nvidia-sdk\Streamline\bin\x64\sl.interposer.dll"))
                ? Ligne("ok", "DLSS", "fichiers de NVIDIA présents")
                : Ligne("attention", "DLSS", "absent : proposé au premier lancement"));
            verifsPile.Children.Add(Hags()
                ? Ligne("ok", "Planification GPU", "activée (génération d'images possible)")
                : Ligne("attention", "Planification GPU", "désactivée : pas de génération d'images"));
            var m = new EtatMemoire();
            if (GlobalMemoryStatusEx(m))
            {
                double go = m.Validable / (1024.0 * 1024 * 1024);
                var texte = go.ToString("0", Fr) + " Go validables (RAM + échange)";
                verifsPile.Children.Add(go >= 47 ? Ligne("ok", "Mémoire", texte)
                    : Ligne("attention", "Mémoire", texte + " : 32 Go d'échange en plus évitent l'erreur 1455"));
            }
        }

        void principal_Actif(bool oui) { if (principal != null) principal.IsEnabled = oui; }

        static string Jeu(string depot)
        {
            try
            {
                var toml = Path.Combine(depot, "victory.toml");
                string dossier = null;
                if (File.Exists(toml))
                    foreach (var l in File.ReadAllLines(toml))
                    {
                        var m = Regex.Match(l, "^\\s*game_dir\\s*=\\s*['\"]([^'\"]+)['\"]");
                        if (m.Success) { dossier = m.Groups[1].Value; break; }
                    }
                if (dossier == null) dossier = Environment.GetEnvironmentVariable("VICTORY_GAME_DIR");
                if (dossier == null) return null;
                var exe = Path.Combine(dossier, "game_scarlett_master.exe");
                return File.Exists(exe) ? dossier : null;
            }
            catch (Exception) { return null; }
        }

        // La planification GPU à accélération matérielle, comme scripts\play-fusion.ps1 : coupée si HwSchMode vaut 1,
        // ou s'il manque avant Windows 11 (build 22000). Le build vient du registre : sans manifeste, .NET Framework
        // répond Windows 8 (9200).
        static bool Hags()
        {
            try
            {
                object v;
                using (var k = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Control\GraphicsDrivers"))
                    v = k == null ? null : k.GetValue("HwSchMode");
                if (v != null) return !(v is int && (int)v == 1);
                int build;
                using (var k = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion"))
                    int.TryParse(k == null ? null : k.GetValue("CurrentBuildNumber") as string, out build);
                return build >= 22000;
            }
            catch (Exception) { return true; }
        }

        // Un chemin long réduit à ses deux derniers dossiers.
        static string Court(string chemin)
        {
            var parts = chemin.TrimEnd('\\').Split('\\');
            return chemin.Length <= 44 || parts.Length < 3 ? chemin : "…\\" + parts[parts.Length - 2] + "\\" + parts[parts.Length - 1];
        }

        static string ChoisirUnDossier(string question)
        {
            using (var d = new System.Windows.Forms.FolderBrowserDialog { Description = question, ShowNewFolderButton = true })
                return d.ShowDialog() == System.Windows.Forms.DialogResult.OK ? d.SelectedPath : null;
        }

        void ChoisirDossier()
        {
            var d = ChoisirUnDossier("Où mettre le lanceur ? (un dossier « Vyron » y sera fait)");
            if (d == null) return;
            cibles.Dossier = Path.GetFileName(d.TrimEnd('\\')).Equals("Vyron", StringComparison.OrdinalIgnoreCase) ? d : Path.Combine(d, "Vyron");
            Verifier();
        }

        void ChoisirDepot()
        {
            var d = ChoisirUnDossier("Le dossier victory-DLSS4 (celui qui contient scripts\\play-fusion.ps1)");
            if (d == null) return;
            if (Installation.EstUnDepot(d)) depot = d;
            Verifier();
        }

        // L'installation (ou la désinstallation), étape par étape à l'écran.
        async void Executer(bool enlever = false)
        {
            if (occupe) return;
            if (Installation.LanceurOuvert(cibles))
            {
                Finir(false, "Le lanceur est ouvert", "Ferme le lanceur installé (Vyron, ou l'ancien GTA VI), puis recommence.", false);
                return;
            }
            occupe = true;
            etapes.Clear();
            etapesPile.Children.Clear();
            var noms = enlever
                ? new[] { "Raccourcis et entrée retirés", "Lanceur effacé" }
                : cibles.AncienInstalle
                    ? new[] { "Copie du lanceur", "Raccourcis", "Inscription dans Windows", "Ancien lanceur GTA VI retiré" }
                    : new[] { "Copie du lanceur", "Raccourcis", "Inscription dans Windows" };
            foreach (var n in noms)
            {
                var e = new Etape(n, n);
                e.Vue.Margin = new Thickness(0, 0, 0, 12);
                etapes.Add(e);
                etapesPile.Children.Add(e.Vue);
            }
            tTitre.Text = enlever ? "Désinstallation…" : "Installation…";
            tDetail.Text = "";
            Avancer(0);
            Basculer(travail, accueil);
            bool bureau = caseBureau != null && caseBureau.Oui, menu = caseMenu != null && caseMenu.Oui;
            try
            {
                if (enlever)
                {
                    await Pas(0, () => { });
                    bool apres = false;
                    await Pas(1, () => { apres = Installation.Desinstaller(cibles); });
                    effacerApres = apres;
                    occupe = false;
                    Finir(true, "C'est désinstallé", "Le jeu, la couche et tes parties sont toujours là ; Jouer.cmd et le Vyron.exe du " +
                        "dossier victory-DLSS4 marchent toujours. Réinstaller : lance « Installer Vyron.exe » de ce dossier.", false);
                }
                else
                {
                    await Pas(0, () => Installation.Copier(cibles));
                    await Pas(1, () => Installation.Raccourcis(cibles, bureau, menu));
                    await Pas(2, () => Installation.Inscrire(cibles, depot));
                    if (etapes.Count > 3) await Pas(3, () => Installation.RetirerAncien(cibles));
                    occupe = false;
                    var ou = new List<string>();
                    if (bureau) ou.Add("sur le Bureau");
                    if (menu) ou.Add("dans le menu Démarrer");
                    Finir(true, "C'est installé",
                        (ou.Count > 0 ? "Vyron est " + string.Join(" et ", ou) + ", et dans les applications installées. " : "Vyron est dans les applications installées. ") +
                        "Quand le lanceur du dossier victory-DLSS4 est reconstruit, celui-ci lui passe la main : pas besoin de réinstaller.", true);
                }
            }
            catch (Exception e)
            {
                occupe = false;
                Finir(false, enlever ? "La désinstallation n'a pas abouti" : "L'installation n'a pas abouti", e.Message, false);
            }
        }

        // Une étape : active, faite (avec un court temps pour qu'on la voie), la barre avance.
        async Task Pas(int i, Action faire)
        {
            etapes[i].Active();
            tDetail.Text = etapes[i].Cle;
            await Task.Delay(capture ? 0 : 280);
            faire();
            etapes[i].Faite();
            Avancer((i + 1) / (double)etapes.Count);
        }

        void Avancer(double part)
        {
            var largeur = (L - Gauche - 40) * part;
            if (capture) { remplissage.Width = largeur; return; }
            remplissage.BeginAnimation(FrameworkElement.WidthProperty, new DoubleAnimation(largeur, TimeSpan.FromMilliseconds(250)));
        }

        void Finir(bool reussi, string titre, string texte, bool ouvrir)
        {
            fTitre.Text = titre;
            fSous.Text = texte;
            fBoutons.Children.Clear();
            if (!reussi && !desinstaller && accueil != null)
            {
                var retour = Bouton.DeMessage("Retour", false);
                retour.Clic += () => Basculer(accueil, fini);
                fBoutons.Children.Add(retour);
            }
            var fermer = Bouton.DeMessage("Fermer", !ouvrir);
            fermer.Clic += Close;
            fBoutons.Children.Add(fermer);
            if (ouvrir)
            {
                var o = Bouton.DeMessage("Ouvrir Vyron", true);
                o.MinWidth = 180;
                o.Effect = new DropShadowEffect { Color = Th.C("#6F2BEF"), BlurRadius = 26, ShadowDepth = 0, Opacity = 0.55 };
                o.Clic += () =>
                {
                    try { using (Process.Start(new ProcessStartInfo(cibles.Lanceur) { UseShellExecute = false, WorkingDirectory = cibles.Dossier })) { } }
                    catch (Exception) { }
                    Close();
                };
                fBoutons.Children.Add(o);
            }
            Basculer(fini, travail.Visibility == Visibility.Visible ? (UIElement)travail : accueil);
        }

        void Basculer(UIElement montrer, UIElement cacher)
        {
            var duree = TimeSpan.FromMilliseconds(capture ? 0 : 200);
            if (cacher != null)
            {
                var c = cacher;
                if (capture) { c.Opacity = 0; c.Visibility = Visibility.Collapsed; }
                else
                {
                    var a = new DoubleAnimation(0, duree);
                    a.Completed += delegate { if (c.Opacity == 0) c.Visibility = Visibility.Collapsed; };
                    c.BeginAnimation(UIElement.OpacityProperty, a);
                }
            }
            montrer.Visibility = Visibility.Visible;
            if (capture) { montrer.BeginAnimation(UIElement.OpacityProperty, null); montrer.Opacity = 1; }
            else montrer.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(1, duree));
        }

        // --capture
        public bool Capturer(string fichier, string vue)
        {
            if (vue == "progression")
            {
                etapes.Clear();
                etapesPile.Children.Clear();
                foreach (var n in new[] { "Copie du lanceur", "Raccourcis", "Inscription dans Windows" })
                {
                    var e = new Etape(n, n);
                    e.Vue.Margin = new Thickness(0, 0, 0, 12);
                    etapes.Add(e);
                    etapesPile.Children.Add(e.Vue);
                }
                tTitre.Text = "Installation…";
                etapes[0].Faite();
                etapes[1].Active();
                tDetail.Text = "Raccourcis";
                Avancer(0.5);
                Basculer(travail, accueil);
            }
            else if (vue == "fini")
            {
                Finir(true, "C'est installé", "Vyron est sur le Bureau et dans le menu Démarrer, et dans les applications installées. " +
                    "Quand le lanceur du dossier victory-DLSS4 est reconstruit, celui-ci lui passe la main : pas besoin de réinstaller.", true);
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
