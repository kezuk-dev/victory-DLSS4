// Ce que le lanceur Vyron (Lanceur.cs) et son installateur (Installateur.cs) partagent : couleurs, polices, le V de
// Vyron, boutons dessinés, étapes avec coche, choix des messages. construire.ps1 compile ce fichier avec chacun des deux.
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
using Polygon = System.Windows.Shapes.Polygon;
using Rectangle = System.Windows.Shapes.Rectangle;

namespace VictoryLanceur
{
    static class Natif
    {
        [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr fenetre, int commande);
        [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr fenetre);
        [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr fenetre);
        [DllImport("dwmapi.dll")] public static extern int DwmSetWindowAttribute(IntPtr fenetre, int attribut, ref int valeur, int taille);
        [DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern uint ExtractIconEx(string fichier, int indice, IntPtr[] grandes, IntPtr[] petites, uint nombre);
        [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr fenetre, uint message, IntPtr w, IntPtr l);
    }

    // Les couleurs et les polices de Vyron : l'encre du fond, le chrome du V pour les textes, et sa lame violet →
    // indigo → cyan, gardée pour ce qui agit (Jouer, le bouton proposé, la version choisie, la barre d'avancement).
    // Les titres en Bahnschrift (le DIN de Windows, en largeur étroite pour les grands), le reste en Segoe UI.
    static class Th
    {
        public static readonly FontFamily Police = new FontFamily("Segoe UI Variable Display, Segoe UI");
        public static readonly FontFamily Titre = new FontFamily("Bahnschrift, Segoe UI Variable Display, Segoe UI");
        public static readonly FontFamily Texte = new FontFamily("Segoe UI Variable Text, Segoe UI");
        public static readonly FontFamily Icones = new FontFamily("Segoe Fluent Icons, Segoe MDL2 Assets");
        public static readonly FontFamily Mono = new FontFamily("Cascadia Mono, Consolas");
        public static readonly Brush Fond = B("#0A0816");
        public static readonly Brush Blanc = B("#FFFFFF");
        public static readonly Brush Doux = B("#C9CCD6");
        public static readonly Brush Pale = B("#8E92A3");
        // Le bout cyan de la lame, éclairci pour se lire en petit : chiffres, liens, coches.
        public static readonly Brush Signal = B("#5CE1F7");
        public static readonly Brush Jaune = B("#FFD27A");
        public static readonly Brush Rouge = B("#FF7A8A");
        public static readonly Brush Accent = Lame(0);
        public static readonly Brush AccentVif = Lame(0.18);
        // Le voile sous une page ouverte, la page, son bord ; un champ ; le texte choisi.
        public static readonly Brush Voile = B("#D905040B");
        public static readonly Brush Boite = B("#FA110E1E");
        public static readonly Brush BordBoite = B("#2BFFFFFF");
        public static readonly Brush Champ = B("#4D000000");
        public static readonly Brush BordChamp = B("#38FFFFFF");
        public static readonly Brush Selection = B("#994636E8");
        // Une ligne d'une liste, au repos et sous la souris.
        public static readonly Brush Rangee = B("#0FFFFFFF");
        public static readonly Brush RangeeDessus = B("#1CFFFFFF");

        public static Color C(string hex) { return (Color)ColorConverter.ConvertFromString(hex); }

        /// La lame, de gauche à droite (`eclat` : 0, ses couleurs ; vers 1, vers le blanc).
        public static Brush Lame(double eclat)
        {
            var g = new LinearGradientBrush { StartPoint = new Point(0, 0.5), EndPoint = new Point(1, 0.5) };
            g.GradientStops.Add(new GradientStop(Eclaircir(C("#B21CF2"), eclat), 0));
            g.GradientStops.Add(new GradientStop(Eclaircir(C("#4636E8"), eclat), 0.55));
            g.GradientStops.Add(new GradientStop(Eclaircir(C("#16D9F5"), eclat), 1));
            g.Freeze();
            return g;
        }

        static Color Eclaircir(Color c, double k)
        {
            return Color.FromRgb((byte)(c.R + (255 - c.R) * k), (byte)(c.G + (255 - c.G) * k), (byte)(c.B + (255 - c.B) * k));
        }

        /// Un titre, en Bahnschrift ; `etroit` pour les grands.
        public static TextBlock D(string texte, double taille, Brush couleur, FontWeight poids, bool etroit = false)
        {
            var t = T(texte, taille, couleur, poids);
            t.FontFamily = Titre;
            if (etroit) t.FontStretch = FontStretches.SemiCondensed;
            return t;
        }

        /// Le nom : le V et « Vyron ».
        public static StackPanel Mot(double taille)
        {
            var p = new StackPanel { Orientation = Orientation.Horizontal };
            var v = Marque.Dessin(taille * 0.0125);
            v.VerticalAlignment = VerticalAlignment.Center;
            v.Margin = new Thickness(0, taille * 0.08, taille * 0.4, 0);
            p.Children.Add(v);
            p.Children.Add(D("Vyron", taille, Blanc, FontWeights.SemiBold));
            return p;
        }

        /// L'icône de Vyron (launcher\icone.ico, dessinée et mise en ressource par construire.ps1), pour la fenêtre et
        /// la barre des tâches.
        public static ImageSource IconeFenetre()
        {
            var flux = Assembly.GetExecutingAssembly().GetManifestResourceStream("VictoryLanceur.icone.ico");
            if (flux == null) return null;
            try { return BitmapFrame.Create(flux, BitmapCreateOptions.None, BitmapCacheOption.OnLoad); }
            catch (Exception) { return null; }
        }

        public static Brush B(string hex)
        {
            var b = new SolidColorBrush(C(hex));
            b.Freeze();
            return b;
        }

        public static Brush Degrade(string de, string a)
        {
            var g = new LinearGradientBrush(C(de), C(a), new Point(0, 0), new Point(1, 1));
            g.Freeze();
            return g;
        }

        public static TextBlock T(string texte, double taille, Brush couleur, FontWeight poids)
        {
            return new TextBlock
            {
                Text = texte, FontSize = taille, Foreground = couleur, FontWeight = poids, FontFamily = Police,
                VerticalAlignment = VerticalAlignment.Center,
            };
        }

        public static TextBlock Icone(string glyphe, double taille, Brush couleur)
        {
            return new TextBlock
            {
                Text = glyphe, FontSize = taille, Foreground = couleur, FontFamily = Icones,
                VerticalAlignment = VerticalAlignment.Center,
            };
        }
    }

    // Le V de Vyron (vyron-web, web/src/components/Mark.tsx) en 134 x 80 : le bras de chrome et la lame.
    static class Marque
    {
        public const double Largeur = 134, Hauteur = 80;
        // La pointe du V, en bas : ce qu'elle désigne se place sous elle.
        public static readonly Point Pointe = new Point(50, 76.7);
        static readonly double[] Bras = { 1.7, 14.2, 21.7, 14.2, 58.3, 60, 50, 73.3 };
        static readonly double[] LameV = { 50, 76.7, 57.5, 46.7, 88.3, 15, 132.5, 1.7, 111.7, 18.3, 61.7, 65 };

        static Brush Pinceau(Point de, Point a, params object[] arrets)
        {
            var g = new LinearGradientBrush { StartPoint = de, EndPoint = a };
            for (int i = 0; i < arrets.Length; i += 2) g.GradientStops.Add(new GradientStop(Th.C((string)arrets[i]), (double)arrets[i + 1]));
            g.Freeze();
            return g;
        }

        public static readonly Brush Chrome = Pinceau(new Point(0, 0), new Point(0, 1), "#FFFFFF", 0.0, "#C9CCD6", 0.55, "#7F8497", 1.0);
        public static readonly Brush LameCouleurs = Pinceau(new Point(1, 0), new Point(0, 1), "#B21CF2", 0.0, "#4636E8", 0.5, "#16D9F5", 1.0);

        static Polygon Forme(double[] xy, double k, Brush b)
        {
            var p = new Polygon { Fill = b, IsHitTestVisible = false };
            for (int i = 0; i < xy.Length; i += 2) p.Points.Add(new Point(xy[i] * k, xy[i + 1] * k));
            return p;
        }

        /// Le V à l'échelle `k` (134 k x 80 k).
        public static Canvas Dessin(double k)
        {
            var c = new Canvas { Width = Largeur * k, Height = Hauteur * k, IsHitTestVisible = false };
            c.Children.Add(Forme(Bras, k, Chrome));
            c.Children.Add(Forme(LameV, k, LameCouleurs));
            return c;
        }

        /// La lame seule, floutée : sa lueur, posée derrière le V.
        public static Canvas Lueur(double k, double flou)
        {
            var c = new Canvas { Width = Largeur * k, Height = Hauteur * k, IsHitTestVisible = false };
            var l = Forme(LameV, k, LameCouleurs);
            l.Effect = new BlurEffect { Radius = flou, KernelType = KernelType.Gaussian };
            c.Children.Add(l);
            return c;
        }
    }

    // Un bouton dessiné : un fond qui s'éclaire sous la souris et s'enfonce un peu au clic.
    sealed class Bouton : Border
    {
        Brush normal, dessus;
        bool presse;
        public event Action Clic;

        public Bouton(UIElement contenu, Brush normal, Brush dessus, CornerRadius coins, Thickness marge)
        {
            this.normal = normal; this.dessus = dessus;
            Background = normal; CornerRadius = coins; Padding = marge; Child = contenu;
            Cursor = Cursors.Hand; SnapsToDevicePixels = true;
            RenderTransformOrigin = new Point(0.5, 0.5);
            RenderTransform = new ScaleTransform(1, 1);
            MouseEnter += delegate { Background = this.dessus; };
            MouseLeave += delegate { Background = this.normal; presse = false; Echelle(1); };
            MouseLeftButtonDown += (s, e) => { presse = true; Echelle(0.97); e.Handled = true; };
            MouseLeftButtonUp += (s, e) =>
            {
                if (!presse) return;
                presse = false; Echelle(1); e.Handled = true;
                if (Clic != null && IsEnabled) Clic();
            };
            IsEnabledChanged += delegate { Opacity = IsEnabled ? 1 : 0.4; };
        }

        public void Couleurs(Brush normal, Brush dessus)
        {
            this.normal = normal; this.dessus = dessus;
            Background = IsMouseOver ? dessus : normal;
        }

        void Echelle(double k)
        {
            var st = (ScaleTransform)RenderTransform;
            var a = new DoubleAnimation(k, TimeSpan.FromMilliseconds(90));
            st.BeginAnimation(ScaleTransform.ScaleXProperty, a);
            st.BeginAnimation(ScaleTransform.ScaleYProperty, a);
        }

        // Un bouton de la barre du haut : icône et texte couleur chrome, un fond seulement sous la souris.
        public static Bouton Pilule(string glyphe, string texte)
        {
            return Pilule(glyphe, Th.T(texte, 13, Th.Doux, FontWeights.SemiBold));
        }

        public static Bouton Pilule(string glyphe, TextBlock texte)
        {
            var pile = new StackPanel { Orientation = Orientation.Horizontal };
            if (glyphe != null)
            {
                var i = Th.Icone(glyphe, 13, Th.Doux);
                i.Margin = new Thickness(0, 1, 8, 0);
                pile.Children.Add(i);
            }
            pile.Children.Add(texte);
            var b = new Bouton(pile, Brushes.Transparent, Th.B("#1CFFFFFF"), new CornerRadius(8), new Thickness(11, 7, 12, 8));
            b.Margin = new Thickness(0, 0, 2, 0);
            return b;
        }

        // Réduire et fermer, en haut à droite (et les petits boutons + et − de la page Image).
        public static Bouton DeFenetre(string glyphe, bool fermer)
        {
            var i = Th.Icone(glyphe, 11, Th.Doux);
            i.HorizontalAlignment = HorizontalAlignment.Center;
            var b = new Bouton(i, Brushes.Transparent, fermer ? Th.B("#E0C42B3C") : Th.B("#1CFFFFFF"), new CornerRadius(8), new Thickness(0));
            b.Width = 40; b.Height = 32;
            b.Margin = new Thickness(6, 0, 0, 0);
            return b;
        }

        // Un bouton de texte dans les messages : plein de la lame (le choix proposé) ou discret.
        public static Bouton DeMessage(string texte, bool principal)
        {
            var t = Th.T(texte, 14, Th.Blanc, FontWeights.SemiBold);
            t.HorizontalAlignment = HorizontalAlignment.Center;
            var b = principal
                ? new Bouton(t, Th.Accent, Th.AccentVif, new CornerRadius(8), new Thickness(20, 9, 20, 10))
                : new Bouton(t, Th.B("#17FFFFFF"), Th.B("#2BFFFFFF"), new CornerRadius(8), new Thickness(20, 9, 20, 10));
            b.Margin = new Thickness(10, 0, 0, 0);
            b.MinWidth = 110;
            return b;
        }

        // Un lien : du texte cyan qui s'éclaire.
        public static Bouton Lien(string texte)
        {
            var t = Th.T(texte, 12.5, Th.Signal, FontWeights.SemiBold);
            var b = new Bouton(t, Brushes.Transparent, Th.B("#1CFFFFFF"), new CornerRadius(6), new Thickness(8, 2, 8, 3));
            return b;
        }
    }

    // Une étape de l'écran de chargement : un point, une coche quand elle est faite.
    sealed class Etape
    {
        public readonly string Cle;
        public readonly StackPanel Vue = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 26, 0) };
        readonly Ellipse point = new Ellipse { Width = 10, Height = 10, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
        readonly TextBlock coche = Th.Icone("\uE73E", 13, Th.Signal);
        readonly TextBlock nom;
        readonly string texte;
        public string Etat = "attente";

        public Etape(string cle, string texte)
        {
            Cle = cle; this.texte = texte;
            coche.HorizontalAlignment = HorizontalAlignment.Center;
            var place = new Grid { Width = 16, Height = 16, Margin = new Thickness(0, 1, 8, 0) };
            place.Children.Add(point);
            place.Children.Add(coche);
            nom = Th.T(texte, 13, Th.Pale, FontWeights.Normal);
            Vue.Children.Add(place);
            Vue.Children.Add(nom);
            Attente();
        }

        public void Attente()
        {
            Etat = "attente";
            Pulse(false);
            point.Visibility = Visibility.Visible; coche.Visibility = Visibility.Collapsed;
            point.Fill = Brushes.Transparent; point.Stroke = Th.Pale; point.StrokeThickness = 1.5;
            nom.Text = texte; nom.Foreground = Th.Pale; nom.FontWeight = FontWeights.Normal;
        }

        public void Active()
        {
            Etat = "active";
            point.Visibility = Visibility.Visible; coche.Visibility = Visibility.Collapsed;
            point.Fill = Th.Accent; point.StrokeThickness = 0;
            nom.Text = texte; nom.Foreground = Th.Blanc; nom.FontWeight = FontWeights.SemiBold;
            Pulse(true);
        }

        public void Faite()
        {
            Etat = "faite";
            Pulse(false);
            point.Visibility = Visibility.Collapsed; coche.Visibility = Visibility.Visible;
            nom.Text = texte; nom.Foreground = Th.Doux; nom.FontWeight = FontWeights.Normal;
        }

        public void Sautee(string pourquoi)
        {
            Etat = "sautee";
            Pulse(false);
            point.Visibility = Visibility.Visible; coche.Visibility = Visibility.Collapsed;
            point.Fill = Th.Pale; point.StrokeThickness = 0;
            nom.Text = string.IsNullOrEmpty(pourquoi) ? texte : texte + ", " + pourquoi;
            nom.Foreground = Th.Pale; nom.FontWeight = FontWeights.Normal;
        }

        void Pulse(bool oui)
        {
            if (!oui) { point.BeginAnimation(UIElement.OpacityProperty, null); point.Opacity = 1; return; }
            var a = new DoubleAnimation(1, 0.3, TimeSpan.FromMilliseconds(650)) { AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever };
            point.BeginAnimation(UIElement.OpacityProperty, a);
        }
    }

    // Un choix dans un message.
    sealed class Choix
    {
        public readonly string Texte;
        public readonly Action Action;
        public readonly bool Principal;
        public Choix(string texte, Action action, bool principal) { Texte = texte; Action = action; Principal = principal; }
    }
}
