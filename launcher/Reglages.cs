// La suite du lanceur (Lanceur.cs) : la page Console, la page Image (gamma, brume au loin, lumière indirecte ;
// la distance de vue expliquée), l'icône de Vyron posée sur la fenêtre du jeu, et la relance que le menu F1 demande.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;

namespace VictoryLanceur
{
    sealed partial class Lanceur
    {
        // ---------------------------------------------------------------------------------------------------
        // L'icône.


        IntPtr grandeIcone, petiteIcone;
        DateTime iconePosee = DateTime.MinValue;

        /// La fenêtre du jeu (victory.exe) prend l'icône de Vyron, dans sa barre de titre et dans la barre des tâches.
        /// Redite toutes les cinq secondes : une relance du jeu fait une autre fenêtre. PostMessage, pas
        /// SendMessage : un jeu occupé ne bloque pas le lanceur.
        void IconeAuJeu()
        {
            if ((DateTime.Now - iconePosee).TotalSeconds < 5) return;
            iconePosee = DateTime.Now;
            if (grandeIcone == IntPtr.Zero)
            {
                var grandes = new IntPtr[1];
                var petites = new IntPtr[1];
                Natif.ExtractIconEx(Assembly.GetExecutingAssembly().Location, 0, grandes, petites, 1);
                grandeIcone = grandes[0];
                petiteIcone = petites[0];
                if (grandeIcone == IntPtr.Zero) return;
            }
            const uint WM_SETICON = 0x0080;
            foreach (var p in Process.GetProcessesByName("victory"))
            {
                try
                {
                    var h = p.MainWindowHandle;
                    if (h == IntPtr.Zero) continue;
                    Natif.PostMessage(h, WM_SETICON, new IntPtr(1), grandeIcone);
                    Natif.PostMessage(h, WM_SETICON, IntPtr.Zero, petiteIcone != IntPtr.Zero ? petiteIcone : grandeIcone);
                }
                catch (InvalidOperationException) { }
                finally { p.Dispose(); }
            }
        }

        /// Le fichier que le menu F1 laisse pour « Enregistrer et relancer » (play-fusion.ps1 -Gui le nomme au jeu).
        string Relance { get { return Path.Combine(donnees, "lanceur-relance.txt"); } }

        // ---------------------------------------------------------------------------------------------------
        // La console : ce que la préparation et le jeu écrivent (les avertissements et erreurs du jeu ; tout est
        // dans son journal), dans le lanceur et non dans une fenêtre de commande à part.

        Grid consoleVoile;
        TextBox consoleTexte;
        TextBlock consoleSous;
        readonly List<string> consoleLignes = new List<string>();
        bool consoleOuverte, consoleChargee;
        static readonly Regex Couleurs = new Regex("\u001b\\[[0-9;]*m");
        const int ConsoleMax = 3000;

        void ConstruireConsole()
        {
            consoleVoile = new Grid { Background = Th.Voile, Visibility = Visibility.Collapsed, Opacity = 0 };
            var g = new Grid();
            g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            g.RowDefinitions.Add(new RowDefinition());
            g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var titre = new StackPanel { Orientation = Orientation.Horizontal };
            var icone = Th.Icone("", 20, Th.Signal);
            icone.Margin = new Thickness(0, 2, 12, 0);
            titre.Children.Add(icone);
            titre.Children.Add(Th.D("Console", 26, Th.Blanc, FontWeights.SemiBold));
            g.Children.Add(titre);
            consoleSous = Th.T("", 13, Th.Doux, FontWeights.Normal);
            consoleSous.Margin = new Thickness(0, 6, 0, 12);
            consoleSous.TextWrapping = TextWrapping.Wrap;
            Grid.SetRow(consoleSous, 1);
            g.Children.Add(consoleSous);
            consoleTexte = new TextBox
            {
                IsReadOnly = true, Background = Th.B("#59000000"), BorderBrush = Th.B("#26FFFFFF"), BorderThickness = new Thickness(1),
                Foreground = Th.Doux, FontFamily = Th.Mono, FontSize = 12.5, TextWrapping = TextWrapping.NoWrap,
                VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
                Padding = new Thickness(10, 8, 10, 8), CaretBrush = Brushes.Transparent, SelectionBrush = Th.Selection,
            };
            Grid.SetRow(consoleTexte, 2);
            g.Children.Add(consoleTexte);
            var boutons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0, 16, 0, 0) };
            var journalB = Bouton.DeMessage("Ouvrir le journal complet", false);
            journalB.Clic += () =>
            {
                var j = journal ?? DernierJournal();
                if (j != null) Ouvrir(j); else Toast("Pas encore de journal.");
            };
            var copier = Bouton.DeMessage("Copier", false);
            copier.Clic += () =>
            {
                try { Clipboard.SetText(string.Join(Environment.NewLine, consoleLignes)); Toast("Console copiée."); }
                catch (Exception) { Toast("Le presse-papiers est occupé ; réessaie."); }
            };
            var fermer = Bouton.DeMessage("Fermer", true);
            fermer.Clic += FermerConsole;
            boutons.Children.Add(journalB);
            boutons.Children.Add(copier);
            boutons.Children.Add(fermer);
            Grid.SetRow(boutons, 3);
            g.Children.Add(boutons);
            var boite = new Border
            {
                Width = 1140, Height = 700, CornerRadius = new CornerRadius(14), Background = Th.Boite,
                BorderBrush = Th.BordBoite, BorderThickness = new Thickness(1), Padding = new Thickness(28, 24, 28, 24),
                HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Child = g,
                Effect = new DropShadowEffect { Color = Colors.Black, BlurRadius = 40, ShadowDepth = 0, Opacity = 0.6 },
            };
            boite.MouseLeftButtonDown += (s, e) => e.Handled = true;
            consoleVoile.Children.Add(boite);
            surface.Children.Add(consoleVoile);
        }

        /// Le dernier journal du jeu (%LOCALAPPDATA%\victory\logs\foxhound-*.log).
        string DernierJournal()
        {
            try
            {
                var dir = new DirectoryInfo(Path.Combine(donnees, "logs"));
                if (!dir.Exists) return null;
                var f = dir.GetFiles("foxhound-*.log").OrderByDescending(x => x.LastWriteTimeUtc).FirstOrDefault();
                return f == null ? null : f.FullName;
            }
            catch (IOException) { return null; }
        }

        void MontrerConsole()
        {
            // Ouverte avant toute partie : ce qu'a écrit la dernière.
            if (!consoleChargee && proc == null && consoleLignes.Count == 0 && File.Exists(sortie))
            {
                try
                {
                    var lignes = File.ReadAllLines(sortie, Encoding.UTF8);
                    AjouterConsole("— La dernière partie (" + File.GetLastWriteTime(sortie).ToString("d MMM HH:mm", Fr) + ") —");
                    foreach (var l in lignes.Skip(Math.Max(0, lignes.Length - ConsoleMax))) if (l.Trim().Length > 0) AjouterConsole(l.Trim('﻿'));
                }
                catch (IOException) { }
            }
            consoleChargee = true;
            consoleSous.Text = proc != null
                ? "En direct : les étapes de la préparation, puis les avertissements et les erreurs du jeu. Tout le reste est dans le journal complet."
                : "Les étapes de la préparation et les avertissements et erreurs du jeu, de la dernière partie. Tout le reste est dans le journal complet.";
            consoleTexte.Text = consoleLignes.Count == 0 ? "(rien pour l'instant : lance une partie)" : string.Join("\n", consoleLignes);
            consoleOuverte = true;
            Basculer(consoleVoile, null);
            consoleTexte.ScrollToEnd();
        }

        void FermerConsole()
        {
            consoleOuverte = false;
            Basculer(null, consoleVoile);
        }

        void AjouterConsole(string l)
        {
            if (consoleLignes == null) return;
            l = Couleurs.Replace(l, "");
            if (l.StartsWith("@@")) return;
            consoleLignes.Add(l);
            if (consoleLignes.Count > ConsoleMax + 500) consoleLignes.RemoveRange(0, 500);
            if (consoleOuverte && consoleTexte != null)
            {
                bool enBas = consoleTexte.VerticalOffset + consoleTexte.ViewportHeight >= consoleTexte.ExtentHeight - 4;
                consoleTexte.AppendText((consoleTexte.Text.Length > 0 ? "\n" : "") + l);
                if (enBas) consoleTexte.ScrollToEnd();
            }
        }

        // ---------------------------------------------------------------------------------------------------
        // La page Image : des réglages du rendu écrits dans victory-settings.txt (que scripts\play-foxhound.ps1
        // applique à chaque lancement, comme ceux du menu F1). Ils comptent au prochain lancement.

        sealed class Reglage
        {
            public readonly string Var, Titre, Aide;
            public readonly string[] Valeurs, Noms;
            // La valeur "" : pas de ligne dans le fichier, le réglage du lanceur (scripts\play-foxhound.ps1).
            public Reglage(string v, string titre, string aide, string[] valeurs, string[] noms)
            {
                Var = v; Titre = titre; Aide = aide; Valeurs = valeurs; Noms = noms;
            }
        }

        static readonly Reglage[] ReglagesImage =
        {
            new Reglage("VICTORY_GAMMA", "Luminosité (gamma)",
                "La courbe de l'image du jeu : au-dessus de 1 les tons moyens s'éclaircissent, en dessous ils foncent ; " +
                "le noir et le blanc restent. Le HUD garde ses couleurs. Avec la génération d'images, un gamma coupe la " +
                "copie sans interface donnée à DLSS (l'interface peut un peu traîner sur les images générées).",
                new[] { "0.8", "0.9", "", "1.1", "1.2", "1.3", "1.4", "1.5" },
                new[] { "0,8 (plus sombre)", "0,9", "1,0 (celle du jeu)", "1,1", "1,2", "1,3", "1,4", "1,5 (plus clair)" }),
            new Reglage("VICTORY_AMBIENT_AIR", "Brume au loin",
                "Ce que l'air peut diffuser, en multiple de la lumière autour (sans ray tracing, les sondes de lumière " +
                "remplissent l'air : voile brun au coucher du soleil, lointain délavé). Plus bas : plus net au loin.",
                new[] { "1", "", "2", "0" },
                new[] { "Légère (1)", "Normale (1,5)", "Plus forte (2)", "Celle du jeu (sans limite)" }),
            new Reglage("VICTORY_AMBIENT", "Lumière indirecte estimée",
                "La lumière qui rebondit, estimée par la couche à la place du ray tracing coupé. Plus haut : intérieurs et " +
                "ombres plus clairs ; coupée : l'image du jeu telle quelle (ombres très sombres).",
                new[] { "0", "0.5", "", "1" },
                new[] { "Coupée", "0,5", "0,8 (normale)", "1 (toute)" }),
        };

        Grid reglagesVoile;
        StackPanel reglagesLignes;
        TextBlock reglagesNote;

        void ConstruireReglages()
        {
            reglagesVoile = new Grid { Background = Th.Voile, Visibility = Visibility.Collapsed, Opacity = 0 };
            var g = new StackPanel();
            var titre = new StackPanel { Orientation = Orientation.Horizontal };
            var icone = Th.Icone("", 20, Th.Signal);
            icone.Margin = new Thickness(0, 2, 12, 0);
            titre.Children.Add(icone);
            titre.Children.Add(Th.D("Image", 26, Th.Blanc, FontWeights.SemiBold));
            g.Children.Add(titre);
            var sous = Th.T("Écrits dans victory-settings.txt, ils comptent au prochain lancement du jeu.", 13, Th.Doux, FontWeights.Normal);
            sous.Margin = new Thickness(0, 6, 0, 14);
            g.Children.Add(sous);
            reglagesLignes = new StackPanel();
            g.Children.Add(reglagesLignes);

            // La distance de vue : ce qu'elle est ici, sans faux réglage.
            var distance = new Border
            {
                Background = Th.B("#26FFFFFF"), CornerRadius = new CornerRadius(10), Padding = new Thickness(16, 12, 16, 12),
                Margin = new Thickness(0, 10, 0, 0),
            };
            var dp = new StackPanel();
            dp.Children.Add(Th.T("Distance de vue", 15, Th.Blanc, FontWeights.SemiBold));
            var dt = Th.T("Elle suit le profil de console de la version choisie : en Series X (versions 4 et 5) le jeu garde " +
                "les détails plus loin qu'en Series S (versions 1 à 3), au prix d'images en moins. La couche n'a pas d'autre " +
                "réglage de distance : il faudrait retrouver dans le jeu les variables de ses niveaux de détail.", 12.5, Th.Doux, FontWeights.Normal);
            dt.TextWrapping = TextWrapping.Wrap;
            dt.Margin = new Thickness(0, 4, 0, 0);
            dp.Children.Add(dt);
            distance.Child = dp;
            g.Children.Add(distance);

            var bas = new Grid { Margin = new Thickness(0, 18, 0, 0) };
            reglagesNote = Th.T("", 13, Th.Signal, FontWeights.SemiBold);
            bas.Children.Add(reglagesNote);
            var boutons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
            var defaut = Bouton.DeMessage("Tout par défaut", false);
            defaut.Clic += () =>
            {
                foreach (var r in ReglagesImage) EcrireReglage(r.Var, "");
                Toast("Réglages d'image remis par défaut.");
                RemplirReglages();
            };
            var fermer = Bouton.DeMessage("Fermer", true);
            fermer.Clic += () => Basculer(null, reglagesVoile);
            boutons.Children.Add(defaut);
            boutons.Children.Add(fermer);
            bas.Children.Add(boutons);
            g.Children.Add(bas);

            var boite = new Border
            {
                Width = 860, CornerRadius = new CornerRadius(14), Background = Th.Boite,
                BorderBrush = Th.BordBoite, BorderThickness = new Thickness(1), Padding = new Thickness(28, 24, 28, 24),
                HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Child = g,
                Effect = new DropShadowEffect { Color = Colors.Black, BlurRadius = 40, ShadowDepth = 0, Opacity = 0.6 },
            };
            boite.MouseLeftButtonDown += (s, e) => e.Handled = true;
            reglagesVoile.Children.Add(boite);
            surface.Children.Add(reglagesVoile);
        }

        void MontrerReglages()
        {
            if (depot == null) return;
            RemplirReglages();
            reglagesNote.Text = JeuOuvert(false) ? "Le jeu est ouvert : ces réglages compteront à sa prochaine ouverture." : "";
            Basculer(reglagesVoile, null);
        }

        void RemplirReglages()
        {
            reglagesLignes.Children.Clear();
            foreach (var r in ReglagesImage)
            {
                var reglage = r;
                var actuel = LireReglage(r.Var);
                int i = Array.IndexOf(r.Valeurs, actuel ?? "");
                var ligne = new Grid { Margin = new Thickness(0, 0, 0, 12) };
                ligne.ColumnDefinitions.Add(new ColumnDefinition());
                ligne.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(330) });
                var gauche = new StackPanel();
                gauche.Children.Add(Th.T(r.Titre, 15, Th.Blanc, FontWeights.SemiBold));
                var aide = Th.T(r.Aide, 12, Th.Pale, FontWeights.Normal);
                aide.TextWrapping = TextWrapping.Wrap;
                aide.Margin = new Thickness(0, 3, 18, 0);
                gauche.Children.Add(aide);
                ligne.Children.Add(gauche);

                var choix = new Grid { VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 2, 0, 0) };
                choix.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(40) });
                choix.ColumnDefinitions.Add(new ColumnDefinition());
                choix.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(40) });
                var moins = Bouton.DeFenetre("", false);
                moins.Margin = new Thickness(0);
                moins.Couleurs(Th.Rangee, Th.RangeeDessus);
                var plus = Bouton.DeFenetre("", false);
                plus.Margin = new Thickness(0);
                plus.Couleurs(Th.Rangee, Th.RangeeDessus);
                Grid.SetColumn(plus, 2);
                var nom = Th.T(i >= 0 ? r.Noms[i] : (actuel ?? "") + " (à la main)", 14, Th.Signal, FontWeights.SemiBold);
                nom.HorizontalAlignment = HorizontalAlignment.Center;
                Grid.SetColumn(nom, 1);
                int at = i;
                moins.Clic += () => ChangerReglage(reglage, at < 0 ? Array.IndexOf(reglage.Valeurs, "") : at - 1);
                plus.Clic += () => ChangerReglage(reglage, at < 0 ? Array.IndexOf(reglage.Valeurs, "") : at + 1);
                moins.IsEnabled = at != 0;
                plus.IsEnabled = at != r.Valeurs.Length - 1;
                choix.Children.Add(moins);
                choix.Children.Add(nom);
                choix.Children.Add(plus);
                Grid.SetColumn(choix, 1);
                ligne.Children.Add(choix);
                reglagesLignes.Children.Add(ligne);
            }
        }

        void ChangerReglage(Reglage r, int i)
        {
            i = Math.Max(0, Math.Min(r.Valeurs.Length - 1, i));
            if (EcrireReglage(r.Var, r.Valeurs[i])) Toast(r.Titre + " : " + r.Noms[i] + " (au prochain lancement).");
            RemplirReglages();
        }

        string FichierReglages { get { return Path.Combine(depot, "victory-settings.txt"); } }

        /// La valeur d'un réglage dans victory-settings.txt ; null s'il n'y est pas.
        string LireReglage(string var)
        {
            try
            {
                if (!File.Exists(FichierReglages)) return null;
                foreach (var l in File.ReadAllLines(FichierReglages))
                {
                    var m = Regex.Match(l, @"^\s*" + var + @"\s*=(.*)$");
                    if (m.Success) return m.Groups[1].Value.Trim();
                }
            }
            catch (IOException) { }
            return null;
        }

        /// Met `valeur` pour `var` dans victory-settings.txt ("" : la ligne retirée, le réglage du lanceur).
        bool EcrireReglage(string var, string valeur)
        {
            try
            {
                var lignes = File.Exists(FichierReglages)
                    ? File.ReadAllLines(FichierReglages).ToList()
                    : new List<string> { "# Saved by the F1 menu; applied over the play settings at every start (an empty value: unset)." };
                lignes.RemoveAll(l => Regex.IsMatch(l, @"^\s*" + var + @"\s*="));
                if (valeur.Length > 0) lignes.Add(var + "=" + valeur);
                if (lignes.Any(l => Regex.IsMatch(l, @"^\s*VICTORY_"))) File.WriteAllLines(FichierReglages, lignes);
                else if (File.Exists(FichierReglages)) File.Delete(FichierReglages);
                return true;
            }
            catch (Exception e)
            {
                Message("Réglages d'image", "victory-settings.txt n'a pas pu être écrit : " + e.Message, false);
                return false;
            }
        }
    }
}
