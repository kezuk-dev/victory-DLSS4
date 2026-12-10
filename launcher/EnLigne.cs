// La suite du lanceur (Lanceur.cs) : le compte en ligne (inscription, connexion) et la liste des serveurs (ceux
// de l'annuaire du serveur de comptes, ceux du réseau local, les favoris), rejoints d'un clic : le jeu se lance et
// se connecte tout seul (VICTORY_NET_AUTORUN), avec le compte (VICTORY_NET_ACCOUNT, VICTORY_NET_TOKEN).
//
// Le protocole est celui de apps\victory-server (crates\victory-net) : des lignes de texte, champs séparés par une
// tabulation, sur la connexion TCP du jeu (port 7777 par défaut). Le serveur parle d'abord (SERVER …), puis :
//   STATUS                          -> STATUS <en ligne> <max> <drapeaux> <nom>
//   REGISTER|LOGIN <nom> <secret>   -> ACCOUNT 1 <nom> <jeton>   |   ACCOUNT 0 <raison>
//   LIST                            -> ENTRY <adresse> <en ligne> <max> <drapeaux> <nom> …, puis END
// et sur le réseau local, en UDP au même port : « VICTORY? » -> « VICTORY! <port> <en ligne> <max> <drapeaux> <nom> ».
// Drapeaux : p mot de passe, c compte obligatoire, h comptes tenus ici, r inscription ouverte.
//
// Le secret est le SHA-256 de « victory-compte », du nom en minuscules et du mot de passe : le mot de passe ne
// passe jamais sur le réseau et le serveur ne le connaît pas. Le jeton de session est gardé chiffré pour cet
// utilisateur de Windows (DPAPI) dans %LOCALAPPDATA%\victory\compte.dat ; les favoris dans serveurs.txt.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Effects;

namespace VictoryLanceur
{
    // Un serveur de la liste.
    sealed class ServeurVu
    {
        public string Adresse, Nom = "", Origine = "", Drapeaux = "";
        public int EnLigne = -1, Max, Ping = -1;
        public bool Repond, Ancien;
        public bool MotDePasse { get { return Drapeaux.Contains("p"); } }
        public bool CompteRequis { get { return Drapeaux.Contains("c"); } }
    }

    // Les échanges avec les serveurs.
    static class Reseau
    {
        public const int PortParDefaut = 7777;
        static readonly UTF8Encoding Utf8 = new UTF8Encoding(false);

        /// "hote", "hote:port", "[v6]" ou "[v6]:port" : l'hôte et le port (7777 sans port).
        public static bool Lire(string adresse, out string hote, out int port)
        {
            hote = null; port = PortParDefaut;
            var a = (adresse ?? "").Trim();
            if (a.Length == 0 || a.Any(char.IsWhiteSpace)) return false;
            if (a.StartsWith("["))
            {
                int f = a.IndexOf(']');
                if (f < 2) return false;
                hote = a.Substring(1, f - 1);
                var reste = a.Substring(f + 1);
                if (reste.Length == 0) return true;
                return reste.StartsWith(":") && int.TryParse(reste.Substring(1), out port) && port > 0 && port < 65536;
            }
            int deux = a.LastIndexOf(':');
            if (deux < 0) { hote = a; return true; }
            if (a.IndexOf(':') != deux) { hote = a; return true; }
            hote = a.Substring(0, deux);
            return hote.Length > 0 && int.TryParse(a.Substring(deux + 1), out port) && port > 0 && port < 65536;
        }

        /// L'adresse écrite toujours de la même façon (hote:port), ou null.
        public static string Normaliser(string adresse)
        {
            string hote; int port;
            if (!Lire(adresse, out hote, out port)) return null;
            return (hote.Contains(':') ? "[" + hote + "]" : hote) + ":" + port.ToString(CultureInfo.InvariantCulture);
        }

        /// Une question à un serveur : sa première ligne (SERVER …) lue, `ligne` envoyée, puis ses réponses jusqu'à
        /// la ligne `fin` (une seule si `fin` est null). `pingMs` : le temps jusqu'à sa première ligne.
        public static List<string> Demander(string adresse, string ligne, string fin, int delaiMs, out int pingMs)
        {
            pingMs = -1;
            string hote; int port;
            if (!Lire(adresse, out hote, out port)) throw new IOException("adresse illisible : " + adresse);
            var lignes = new List<string>();
            using (var c = new TcpClient(hote.Contains(':') ? AddressFamily.InterNetworkV6 : AddressFamily.InterNetwork))
            {
                var debut = Stopwatch.StartNew();
                var connexion = c.ConnectAsync(hote, port);
                try
                {
                    if (!connexion.Wait(delaiMs)) throw new IOException("pas de réponse de " + adresse);
                }
                catch (AggregateException e) { throw new IOException(Raison(e)); }
                c.NoDelay = true;
                var flux = c.GetStream();
                flux.ReadTimeout = delaiMs;
                flux.WriteTimeout = delaiMs;
                var lecteur = new StreamReader(flux, Utf8);
                string premiere;
                try { premiere = lecteur.ReadLine(); }
                catch (IOException) { throw new IOException("pas de réponse de " + adresse); }
                pingMs = (int)debut.ElapsedMilliseconds;
                if (premiere == null || !premiere.StartsWith("SERVER\t")) throw new IOException("ce n'est pas un serveur VIctory");
                var octets = Utf8.GetBytes(ligne + "\n");
                flux.Write(octets, 0, octets.Length);
                while (true)
                {
                    string l;
                    try { l = lecteur.ReadLine(); }
                    catch (IOException) { break; }
                    if (l == null) break;
                    l = l.TrimEnd('\r');
                    if (l.Length == 0) continue;
                    if (fin != null && l == fin) break;
                    lignes.Add(l);
                    if (fin == null) break;
                }
            }
            return lignes;
        }

        /// Les serveurs du réseau local qui répondent en `dureeMs` (ports 7777 à 7780).
        public static List<ServeurVu> Chercher(int dureeMs)
        {
            var vus = new Dictionary<string, ServeurVu>(StringComparer.OrdinalIgnoreCase);
            var locales = new HashSet<string>();
            try
            {
                foreach (var carte in NetworkInterface.GetAllNetworkInterfaces())
                    foreach (var a in carte.GetIPProperties().UnicastAddresses)
                        locales.Add(a.Address.ToString());
            }
            catch (NetworkInformationException) { }
            try
            {
                using (var u = new UdpClient(0))
                {
                    u.EnableBroadcast = true;
                    u.Client.ReceiveTimeout = 150;
                    var question = Encoding.ASCII.GetBytes("VICTORY?\n");
                    for (int p = PortParDefaut; p <= PortParDefaut + 3; p++)
                    {
                        foreach (var vers in new[] { IPAddress.Broadcast, IPAddress.Loopback })
                        {
                            try { u.Send(question, question.Length, new IPEndPoint(vers, p)); }
                            catch (SocketException) { }
                        }
                    }
                    var montre = Stopwatch.StartNew();
                    while (montre.ElapsedMilliseconds < dureeMs)
                    {
                        IPEndPoint de = null;
                        byte[] r;
                        try { r = u.Receive(ref de); }
                        catch (SocketException) { continue; }
                        var t = Utf8.GetString(r).TrimEnd('\n', '\r').Split('\t');
                        int port;
                        if (t.Length < 6 || t[0] != "VICTORY!" || !int.TryParse(t[1], out port)) continue;
                        // Ce PC lui-même : 127.0.0.1, une seule fois quelle que soit la carte qui a répondu.
                        var ip = de.Address.IsIPv4MappedToIPv6 ? de.Address.MapToIPv4() : de.Address;
                        var hote = IPAddress.IsLoopback(ip) || locales.Contains(ip.ToString()) ? "127.0.0.1" : ip.ToString();
                        var adresse = hote + ":" + port.ToString(CultureInfo.InvariantCulture);
                        if (vus.ContainsKey(adresse)) continue;
                        var s = new ServeurVu { Adresse = adresse, Origine = hote == "127.0.0.1" ? "Ce PC" : "Réseau local", Drapeaux = t[4], Nom = t[5], Repond = true };
                        int.TryParse(t[2], out s.EnLigne);
                        int.TryParse(t[3], out s.Max);
                        vus[adresse] = s;
                    }
                }
            }
            catch (SocketException) { }
            return vus.Values.ToList();
        }

        /// Le secret du mot de passe, ce qui passe sur le réseau à sa place.
        public static string Secret(string nom, string motDePasse)
        {
            using (var h = SHA256.Create())
            {
                var octets = h.ComputeHash(Utf8.GetBytes("victory-compte\0" + nom.Trim().ToLowerInvariant() + "\0" + motDePasse));
                return string.Concat(octets.Select(b => b.ToString("x2", CultureInfo.InvariantCulture)));
            }
        }

        /// Le message d'une erreur, sans l'emballage des tâches.
        public static string Raison(Exception e)
        {
            while ((e is AggregateException || e is System.Reflection.TargetInvocationException) && e.InnerException != null) e = e.InnerException;
            var s = e as SocketException;
            if (s != null)
            {
                switch (s.SocketErrorCode)
                {
                    case SocketError.ConnectionRefused: return "connexion refusée : le serveur ne tourne pas, ou pas sur ce port";
                    case SocketError.TimedOut: return "pas de réponse (pare-feu, box, adresse ?)";
                    case SocketError.HostNotFound: case SocketError.NoData: return "adresse introuvable";
                }
            }
            return e.Message;
        }
    }

    sealed partial class Lanceur
    {
        // ---------------------------------------------------------------------------------------------------
        // Le compte.

        string compteNom, compteJeton, compteHub = "127.0.0.1:7777";
        // Le serveur à rejoindre au prochain lancement (« adresse [mot de passe] »), choisi dans la liste.
        string rejoindre;
        static readonly byte[] Entropie = Encoding.UTF8.GetBytes("VIctory-Fusion compte en ligne");

        string FichierCompte { get { return Path.Combine(donnees, "compte.dat"); } }
        string FichierFavoris { get { return Path.Combine(donnees, "serveurs.txt"); } }

        Grid compteVoile, serveursVoile;
        TextBox champHub, champNom, champAjout;
        PasswordBox champMdp, champMdpServeur;
        TextBlock compteEtat, compteQui, comptePilule, serveursEtat, mdpServeurTitre;
        StackPanel compteFormulaire, compteConnecte, serveursListe;
        Border mdpServeurLigne;
        Bouton boutonCreer, boutonConnecter, boutonDeconnecter;
        ServeurVu serveurAvecMdp;
        bool recherche;

        void LireCompte()
        {
            try
            {
                if (!File.Exists(FichierCompte)) return;
                var clair = ProtectedData.Unprotect(File.ReadAllBytes(FichierCompte), Entropie, DataProtectionScope.CurrentUser);
                foreach (var l in Encoding.UTF8.GetString(clair).Split('\n'))
                {
                    int i = l.IndexOf('=');
                    if (i < 0) continue;
                    var k = l.Substring(0, i).Trim();
                    var v = l.Substring(i + 1).Trim();
                    if (k == "hub" && v.Length > 0) compteHub = v;
                    else if (k == "nom" && v.Length > 0) compteNom = v;
                    else if (k == "jeton" && v.Length > 0) compteJeton = v;
                }
                if (compteNom == null || compteJeton == null) { compteNom = null; compteJeton = null; }
            }
            catch (Exception) { compteNom = null; compteJeton = null; }
        }

        void EcrireCompte()
        {
            try
            {
                Directory.CreateDirectory(donnees);
                var texte = "hub=" + compteHub + "\nnom=" + (compteNom ?? "") + "\njeton=" + (compteJeton ?? "") + "\n";
                File.WriteAllBytes(FichierCompte, ProtectedData.Protect(Encoding.UTF8.GetBytes(texte), Entropie, DataProtectionScope.CurrentUser));
            }
            catch (Exception e) { Toast("Le compte n'a pas pu être gardé : " + e.Message); }
        }

        List<string> LireFavoris()
        {
            var l = new List<string>();
            try
            {
                if (File.Exists(FichierFavoris))
                    foreach (var x in File.ReadAllLines(FichierFavoris))
                    {
                        var a = Reseau.Normaliser(x.Trim());
                        if (a != null && !x.TrimStart().StartsWith("#") && !l.Contains(a)) l.Add(a);
                    }
            }
            catch (IOException) { }
            return l;
        }

        void EcrireFavoris(List<string> favoris)
        {
            try
            {
                Directory.CreateDirectory(donnees);
                var lignes = new List<string> { "# Les serveurs favoris du lanceur (Serveurs > Ajouter) : une adresse par ligne, ip[:port]." };
                lignes.AddRange(favoris);
                File.WriteAllLines(FichierFavoris, lignes);
            }
            catch (IOException e) { Toast("Les favoris n'ont pas pu être gardés : " + e.Message); }
        }

        static TextBox Champ(string texte)
        {
            return new TextBox
            {
                Text = texte, FontFamily = Th.Texte, FontSize = 15, Foreground = Th.Blanc, Background = Th.Champ,
                BorderBrush = Th.BordChamp, BorderThickness = new Thickness(1), Padding = new Thickness(10, 7, 10, 7),
                CaretBrush = Th.Blanc, SelectionBrush = Th.Selection,
            };
        }

        static PasswordBox ChampSecret()
        {
            return new PasswordBox
            {
                FontFamily = Th.Texte, FontSize = 15, Foreground = Th.Blanc, Background = Th.Champ,
                BorderBrush = Th.BordChamp, BorderThickness = new Thickness(1), Padding = new Thickness(10, 7, 10, 7),
                CaretBrush = Th.Blanc, SelectionBrush = Th.Selection,
            };
        }

        static StackPanel Etiquette(string texte, UIElement champ, string aide)
        {
            var p = new StackPanel { Margin = new Thickness(0, 0, 0, 14) };
            p.Children.Add(Th.T(texte, 13, Th.Doux, FontWeights.SemiBold));
            var c = champ as FrameworkElement;
            if (c != null) c.Margin = new Thickness(0, 5, 0, 0);
            p.Children.Add(champ);
            if (aide != null)
            {
                var a = Th.T(aide, 11.5, Th.Pale, FontWeights.Normal);
                a.TextWrapping = TextWrapping.Wrap;
                a.Margin = new Thickness(0, 4, 0, 0);
                p.Children.Add(a);
            }
            return p;
        }

        static Border Boite(UIElement contenu, double largeur)
        {
            var b = new Border
            {
                Width = largeur, CornerRadius = new CornerRadius(14), Background = Th.Boite,
                BorderBrush = Th.BordBoite, BorderThickness = new Thickness(1), Padding = new Thickness(28, 24, 28, 24),
                HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Child = contenu,
                Effect = new DropShadowEffect { Color = Colors.Black, BlurRadius = 40, ShadowDepth = 0, Opacity = 0.6 },
            };
            b.MouseLeftButtonDown += (s, e) => e.Handled = true;
            return b;
        }

        static StackPanel Titre(string glyphe, string texte)
        {
            var titre = new StackPanel { Orientation = Orientation.Horizontal };
            var icone = Th.Icone(glyphe, 20, Th.Signal);
            icone.Margin = new Thickness(0, 2, 12, 0);
            titre.Children.Add(icone);
            titre.Children.Add(Th.D(texte, 26, Th.Blanc, FontWeights.SemiBold));
            return titre;
        }

        /// Les deux pilules du haut : Serveurs, et le compte (son nom, ou « Se connecter »).
        void AjouterPilulesEnLigne(StackPanel haut)
        {
            LireCompte();
            var serveurs = Bouton.Pilule("", "Serveurs");
            serveurs.ToolTip = "Les serveurs multijoueur : ceux de ton serveur de comptes, ceux du réseau local et tes favoris ; les rejoindre d'un clic";
            serveurs.Clic += MontrerServeurs;
            haut.Children.Add(serveurs);
            comptePilule = Th.T("", 13, Th.Doux, FontWeights.SemiBold);
            var compte = Bouton.Pilule("", comptePilule);
            compte.ToolTip = "Ton compte en ligne : inscription et connexion";
            compte.Clic += MontrerCompte;
            haut.Children.Add(compte);
            MajCompte();
        }

        void MajCompte()
        {
            if (comptePilule != null) comptePilule.Text = compteJeton != null ? compteNom : "Se connecter";
            if (compteFormulaire == null) return;
            bool connecte = compteJeton != null;
            compteFormulaire.Visibility = connecte ? Visibility.Collapsed : Visibility.Visible;
            compteConnecte.Visibility = connecte ? Visibility.Visible : Visibility.Collapsed;
            boutonCreer.Visibility = boutonConnecter.Visibility = connecte ? Visibility.Collapsed : Visibility.Visible;
            boutonDeconnecter.Visibility = connecte ? Visibility.Visible : Visibility.Collapsed;
            if (connecte) compteQui.Text = "Connecté en tant que " + compteNom + " sur " + compteHub + ".";
        }

        void ConstruireEnLigne()
        {
            // La page Compte.
            compteVoile = new Grid { Background = Th.Voile, Visibility = Visibility.Collapsed, Opacity = 0 };
            var g = new StackPanel();
            g.Children.Add(Titre("", "Compte en ligne"));
            var sous = Th.T("Un compte sur ton serveur de comptes te garde ton pseudo et t'ouvre les serveurs qui demandent un compte. " +
                "Le mot de passe ne quitte pas ce PC : seule son empreinte part au serveur.", 13, Th.Doux, FontWeights.Normal);
            sous.TextWrapping = TextWrapping.Wrap;
            sous.Margin = new Thickness(0, 6, 0, 18);
            g.Children.Add(sous);

            compteFormulaire = new StackPanel();
            champHub = Champ(compteHub);
            compteFormulaire.Children.Add(Etiquette("Serveur de comptes", champHub,
                "L'adresse d'un victory-server (ip ou ip:port ; 127.0.0.1 si c'est le tien, sur ce PC). Ses comptes valent sur lui et sur les serveurs inscrits à son annuaire."));
            champNom = Champ(compteNom ?? "");
            compteFormulaire.Children.Add(Etiquette("Pseudo", champNom, "3 à 24 lettres, chiffres, _ - ."));
            champMdp = ChampSecret();
            compteFormulaire.Children.Add(Etiquette("Mot de passe", champMdp, "6 caractères au moins."));
            g.Children.Add(compteFormulaire);

            compteConnecte = new StackPanel { Margin = new Thickness(0, 0, 0, 10) };
            compteQui = Th.T("", 16, Th.Blanc, FontWeights.SemiBold);
            compteQui.TextWrapping = TextWrapping.Wrap;
            compteConnecte.Children.Add(compteQui);
            var aideConnecte = Th.T("Le jeu se connecte avec ce compte quand tu rejoins un serveur depuis la liste (Serveurs).", 12.5, Th.Doux, FontWeights.Normal);
            aideConnecte.TextWrapping = TextWrapping.Wrap;
            aideConnecte.Margin = new Thickness(0, 6, 0, 0);
            compteConnecte.Children.Add(aideConnecte);
            g.Children.Add(compteConnecte);

            var bas = new Grid { Margin = new Thickness(0, 8, 0, 0) };
            compteEtat = Th.T("", 13, Th.Signal, FontWeights.SemiBold);
            compteEtat.TextWrapping = TextWrapping.Wrap;
            compteEtat.MaxWidth = 300;
            compteEtat.HorizontalAlignment = HorizontalAlignment.Left;
            bas.Children.Add(compteEtat);
            var boutons = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
            var deconnecter = boutonDeconnecter = Bouton.DeMessage("Se déconnecter", false);
            deconnecter.Clic += () =>
            {
                compteNom = null; compteJeton = null;
                EcrireCompte();
                MajCompte();
                compteEtat.Text = "";
                Toast("Déconnecté du compte.");
            };
            boutonCreer = Bouton.DeMessage("Créer un compte", false);
            boutonCreer.Clic += () => ActionCompte(true);
            boutonConnecter = Bouton.DeMessage("Se connecter", true);
            boutonConnecter.Clic += () => ActionCompte(false);
            var fermer = Bouton.DeMessage("Fermer", false);
            fermer.Clic += () => Basculer(null, compteVoile);
            boutons.Children.Add(fermer);
            boutons.Children.Add(deconnecter);
            boutons.Children.Add(boutonCreer);
            boutons.Children.Add(boutonConnecter);
            bas.Children.Add(boutons);
            g.Children.Add(bas);
            compteVoile.Children.Add(Boite(g, 720));
            surface.Children.Add(compteVoile);

            // La page Serveurs.
            serveursVoile = new Grid { Background = Th.Voile, Visibility = Visibility.Collapsed, Opacity = 0 };
            var s = new Grid();
            for (int i = 0; i < 5; i++) s.RowDefinitions.Add(new RowDefinition { Height = i == 2 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
            s.Children.Add(Titre("", "Serveurs"));
            serveursEtat = Th.T("", 13, Th.Doux, FontWeights.Normal);
            serveursEtat.TextWrapping = TextWrapping.Wrap;
            serveursEtat.Margin = new Thickness(0, 6, 0, 14);
            Grid.SetRow(serveursEtat, 1);
            s.Children.Add(serveursEtat);
            serveursListe = new StackPanel();
            var defile = new ScrollViewer { Content = serveursListe, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
            Grid.SetRow(defile, 2);
            s.Children.Add(defile);

            // Le mot de passe d'un serveur qui en demande un.
            var mp = new Grid();
            mp.ColumnDefinitions.Add(new ColumnDefinition());
            mp.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(320) });
            mp.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            mdpServeurTitre = Th.T("", 14, Th.Blanc, FontWeights.SemiBold);
            mp.Children.Add(mdpServeurTitre);
            champMdpServeur = ChampSecret();
            Grid.SetColumn(champMdpServeur, 1);
            mp.Children.Add(champMdpServeur);
            var entrer = Bouton.DeMessage("Rejoindre", true);
            entrer.Clic += () => { if (serveurAvecMdp != null) Lancer(serveurAvecMdp, champMdpServeur.Password); };
            Grid.SetColumn(entrer, 2);
            mp.Children.Add(entrer);
            mdpServeurLigne = new Border
            {
                Child = mp, Background = Th.Rangee, CornerRadius = new CornerRadius(8), Padding = new Thickness(14, 10, 10, 10),
                Margin = new Thickness(0, 12, 0, 0), Visibility = Visibility.Collapsed,
            };
            Grid.SetRow(mdpServeurLigne, 3);
            s.Children.Add(mdpServeurLigne);

            var piedS = new Grid { Margin = new Thickness(0, 16, 0, 0) };
            piedS.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(280) });
            piedS.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            piedS.ColumnDefinitions.Add(new ColumnDefinition());
            champAjout = Champ("");
            champAjout.ToolTip = "ip ou ip:port d'un serveur à garder dans la liste";
            piedS.Children.Add(champAjout);
            var ajouter = Bouton.DeMessage("Ajouter", false);
            ajouter.Clic += AjouterFavori;
            Grid.SetColumn(ajouter, 1);
            piedS.Children.Add(ajouter);
            var droite = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
            var actualiser = Bouton.DeMessage("Actualiser", false);
            actualiser.Clic += Actualiser;
            var fermerS = Bouton.DeMessage("Fermer", true);
            fermerS.Clic += () => Basculer(null, serveursVoile);
            droite.Children.Add(actualiser);
            droite.Children.Add(fermerS);
            Grid.SetColumn(droite, 2);
            piedS.Children.Add(droite);
            Grid.SetRow(piedS, 4);
            s.Children.Add(piedS);
            var boiteS = Boite(s, 1140);
            boiteS.Height = 700;
            serveursVoile.Children.Add(boiteS);
            surface.Children.Add(serveursVoile);
            MajCompte();
        }

        bool EnLigneOuvert(Grid voile) { return voile != null && voile.Visibility == Visibility.Visible && voile.Opacity > 0; }

        /// Les touches quand une des deux pages est ouverte : Échap la ferme, Entrée valide ; les autres vont aux champs.
        bool ToucheEnLigne(KeyEventArgs e)
        {
            if (EnLigneOuvert(compteVoile))
            {
                if (e.Key == Key.Escape) { Basculer(null, compteVoile); e.Handled = true; }
                else if (e.Key == Key.Enter) { if (compteJeton == null) ActionCompte(false); e.Handled = true; }
                return true;
            }
            if (EnLigneOuvert(serveursVoile))
            {
                if (e.Key == Key.Escape) { Basculer(null, serveursVoile); e.Handled = true; }
                else if (e.Key == Key.Enter)
                {
                    if (champAjout.IsKeyboardFocused) AjouterFavori();
                    else if (champMdpServeur.IsKeyboardFocused && serveurAvecMdp != null) Lancer(serveurAvecMdp, champMdpServeur.Password);
                    e.Handled = true;
                }
                return true;
            }
            return false;
        }

        void MontrerCompte()
        {
            compteEtat.Text = "";
            champHub.Text = compteHub;
            if (compteNom != null) champNom.Text = compteNom;
            MajCompte();
            Basculer(compteVoile, null);
            if (compteJeton == null) (champNom.Text.Length == 0 ? (UIElement)champNom : champMdp).Focus();
        }

        void ActionCompte(bool creer)
        {
            var hub = Reseau.Normaliser(champHub.Text);
            var nom = champNom.Text.Trim();
            var mdp = champMdp.Password;
            if (hub == null) { compteEtat.Text = "L'adresse du serveur de comptes est illisible (ip ou ip:port)."; return; }
            if (!Regex.IsMatch(nom, @"^[\p{L}\p{N}_.\-]{3,24}$")) { compteEtat.Text = "Pseudo : 3 à 24 lettres, chiffres, _ - ."; return; }
            if (mdp.Length < 6) { compteEtat.Text = "Mot de passe : 6 caractères au moins."; return; }
            compteEtat.Text = creer ? "Création du compte…" : "Connexion…";
            boutonCreer.IsEnabled = boutonConnecter.IsEnabled = false;
            var ligne = (creer ? "REGISTER" : "LOGIN") + "\t" + nom + "\t" + Reseau.Secret(nom, mdp);
            Task.Run(() =>
            {
                string erreur = null, vrai = null, jeton = null;
                try
                {
                    int ping;
                    var l = Reseau.Demander(hub, ligne, null, 6000, out ping);
                    var t = l.Count > 0 ? l[0].Split('\t') : new string[0];
                    if (t.Length >= 4 && t[0] == "ACCOUNT" && t[1] == "1") { vrai = t[2]; jeton = t[3]; }
                    else if (t.Length >= 3 && t[0] == "ACCOUNT") erreur = t[2];
                    else if (t.Length >= 2 && t[0] == "DENY") erreur = "ce serveur ne tient pas de comptes (une version plus ancienne ?) : " + t[1];
                    else erreur = "réponse inattendue du serveur";
                }
                catch (Exception x) { erreur = Reseau.Raison(x); }
                Dispatcher.Invoke(new Action(() =>
                {
                    boutonCreer.IsEnabled = boutonConnecter.IsEnabled = true;
                    if (erreur != null) { compteEtat.Text = erreur; return; }
                    compteNom = vrai; compteJeton = jeton; compteHub = hub;
                    EcrireCompte();
                    champMdp.Clear();
                    compteEtat.Text = "";
                    MajCompte();
                    Toast(creer ? "Compte " + vrai + " créé : tu es connecté." : "Connecté en tant que " + vrai + ".");
                }));
            });
        }

        void MontrerServeurs()
        {
            mdpServeurLigne.Visibility = Visibility.Collapsed;
            serveurAvecMdp = null;
            Basculer(serveursVoile, null);
            Actualiser();
        }

        void AjouterFavori()
        {
            var a = Reseau.Normaliser(champAjout.Text);
            if (a == null) { Toast("Adresse illisible : ip ou ip:port (7777 par défaut)."); return; }
            var f = LireFavoris();
            if (!f.Contains(a)) f.Add(a);
            EcrireFavoris(f);
            champAjout.Text = "";
            Toast(a + " ajouté aux favoris.");
            Actualiser();
        }

        void RetirerFavori(string adresse)
        {
            var f = LireFavoris();
            f.Remove(adresse);
            EcrireFavoris(f);
            Toast(adresse + " retiré des favoris.");
            Actualiser();
        }

        /// La liste : l'annuaire du serveur de comptes, le réseau local, les favoris ; puis l'état de chacun.
        void Actualiser()
        {
            if (recherche) return;
            recherche = true;
            serveursEtat.Text = "Recherche des serveurs (annuaire de " + compteHub + ", réseau local, favoris)…";
            var hub = compteHub;
            var favoris = LireFavoris();
            Task.Run(() =>
            {
                var vus = new Dictionary<string, ServeurVu>(StringComparer.OrdinalIgnoreCase);
                var notes = new List<string>();
                if (!string.IsNullOrEmpty(hub))
                {
                    try
                    {
                        int ping;
                        foreach (var e in Reseau.Demander(hub, "LIST", "END", 3000, out ping))
                        {
                            var t = e.Split('\t');
                            if (t.Length < 6 || t[0] != "ENTRY") continue;
                            // Vide : le serveur de comptes lui-même ; « :port » : un serveur sur le même PC que lui.
                            string adresse;
                            if (t[1].Length == 0) adresse = hub;
                            else if (t[1].StartsWith(":"))
                            {
                                string hoteHub; int portHub;
                                adresse = Reseau.Lire(hub, out hoteHub, out portHub)
                                    ? Reseau.Normaliser((hoteHub.Contains(':') ? "[" + hoteHub + "]" : hoteHub) + t[1]) : null;
                            }
                            else adresse = Reseau.Normaliser(t[1]);
                            if (adresse == null || vus.ContainsKey(adresse)) continue;
                            var s = new ServeurVu { Adresse = adresse, Origine = t[1].Length == 0 ? "Serveur de comptes" : "Annuaire", Drapeaux = t[4], Nom = t[5] };
                            int.TryParse(t[2], out s.EnLigne);
                            int.TryParse(t[3], out s.Max);
                            vus[adresse] = s;
                        }
                    }
                    catch (Exception x) { notes.Add("annuaire de " + hub + " : " + Reseau.Raison(x)); }
                }
                foreach (var s in Reseau.Chercher(900))
                    if (!vus.ContainsKey(s.Adresse)) vus[s.Adresse] = s;
                foreach (var f in favoris)
                {
                    ServeurVu deja;
                    if (vus.TryGetValue(f, out deja)) deja.Origine += " · favori";
                    else vus[f] = new ServeurVu { Adresse = f, Origine = "Favori" };
                }
                Parallel.ForEach(vus.Values, new ParallelOptions { MaxDegreeOfParallelism = 8 }, s =>
                {
                    try
                    {
                        int ping;
                        var l = Reseau.Demander(s.Adresse, "STATUS", null, 2500, out ping);
                        s.Ping = ping;
                        s.Repond = true;
                        var t = l.Count > 0 ? l[0].Split('\t') : new string[0];
                        if (t.Length >= 5 && t[0] == "STATUS")
                        {
                            int.TryParse(t[1], out s.EnLigne);
                            int.TryParse(t[2], out s.Max);
                            s.Drapeaux = t[3];
                            s.Nom = t[4];
                        }
                        else s.Ancien = true;
                    }
                    catch (Exception) { s.Repond = false; }
                });
                var liste = vus.Values.OrderByDescending(x => x.Repond).ThenBy(x => x.Origine.StartsWith("Favori") ? 1 : 0)
                    .ThenBy(x => x.Nom, StringComparer.CurrentCultureIgnoreCase).ToList();
                Dispatcher.Invoke(new Action(() =>
                {
                    recherche = false;
                    RemplirServeurs(liste, favoris);
                    int ouverts = liste.Count(x => x.Repond);
                    serveursEtat.Text = (liste.Count == 0
                        ? "Aucun serveur trouvé. Lance victory-server (apps\\victory-server) ou ajoute l'adresse d'un ami en bas."
                        : ouverts + " serveur" + (ouverts > 1 ? "s" : "") + " en ligne sur " + liste.Count + ". " +
                          (compteJeton != null ? "Tu joueras en tant que " + compteNom + "." : "Pas connecté à un compte : ton pseudo sera celui du jeu (F8, /name)."))
                        + (notes.Count > 0 ? "  (" + string.Join(" ; ", notes) + ")" : "");
                }));
            });
        }

        void RemplirServeurs(List<ServeurVu> liste, List<string> favoris)
        {
            serveursListe.Children.Clear();
            foreach (var s in liste)
            {
                var serveur = s;
                var ligne = new Grid { Margin = new Thickness(0, 0, 0, 8) };
                ligne.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(30) });
                ligne.ColumnDefinitions.Add(new ColumnDefinition());
                ligne.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(120) });
                ligne.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(90) });
                ligne.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var etat = new System.Windows.Shapes.Ellipse
                {
                    Width = 10, Height = 10, Fill = s.Repond ? Th.B("#5BE38D") : Th.Pale,
                    HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center,
                };
                ligne.Children.Add(etat);
                var gauche = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
                var haut = new StackPanel { Orientation = Orientation.Horizontal };
                haut.Children.Add(Th.T(s.Nom.Length > 0 ? s.Nom : s.Adresse, 15.5, s.Repond ? Th.Blanc : Th.Pale, FontWeights.SemiBold));
                if (s.MotDePasse)
                {
                    var cadenas = Th.Icone("", 12, Th.Signal);
                    cadenas.Margin = new Thickness(8, 2, 0, 0);
                    cadenas.ToolTip = "Mot de passe";
                    haut.Children.Add(cadenas);
                }
                if (s.CompteRequis)
                {
                    var c = Th.T("compte requis", 10.5, Th.Signal, FontWeights.Bold);
                    c.Margin = new Thickness(8, 1, 0, 0);
                    haut.Children.Add(c);
                }
                gauche.Children.Add(haut);
                var detail = s.Adresse + "  ·  " + s.Origine + (s.Repond ? "" : "  ·  ne répond pas") + (s.Ancien ? "  ·  ancienne version du serveur" : "");
                gauche.Children.Add(Th.T(detail, 12, Th.Pale, FontWeights.Normal));
                Grid.SetColumn(gauche, 1);
                ligne.Children.Add(gauche);
                var joueurs = Th.T(s.EnLigne >= 0 ? s.EnLigne + " / " + s.Max + " joueurs" : "—", 13.5, Th.Doux, FontWeights.SemiBold);
                Grid.SetColumn(joueurs, 2);
                ligne.Children.Add(joueurs);
                var ping = Th.T(s.Ping >= 0 ? s.Ping + " ms" : "", 13, s.Ping >= 0 && s.Ping < 80 ? Th.Doux : Th.Jaune, FontWeights.Normal);
                Grid.SetColumn(ping, 3);
                ligne.Children.Add(ping);
                var actions = new StackPanel { Orientation = Orientation.Horizontal };
                if (favoris.Contains(s.Adresse))
                {
                    var retirer = Bouton.Lien("Retirer");
                    retirer.Clic += () => RetirerFavori(serveur.Adresse);
                    retirer.VerticalAlignment = VerticalAlignment.Center;
                    actions.Children.Add(retirer);
                }
                var rejoindreB = Bouton.DeMessage("Rejoindre", s.Repond);
                rejoindreB.IsEnabled = s.Repond && (s.Max == 0 || s.EnLigne < s.Max);
                rejoindreB.Clic += () => Rejoindre(serveur);
                actions.Children.Add(rejoindreB);
                Grid.SetColumn(actions, 4);
                ligne.Children.Add(actions);
                serveursListe.Children.Add(new Border
                {
                    Child = ligne, Background = Th.Rangee, CornerRadius = new CornerRadius(8), Padding = new Thickness(14, 10, 10, 10),
                    Margin = new Thickness(0, 0, 6, 8),
                });
            }
        }

        void Rejoindre(ServeurVu s)
        {
            if (s.CompteRequis && compteJeton == null)
            {
                Toast("Ce serveur demande un compte : connecte-toi (ou crée-le) d'abord.");
                Basculer(null, serveursVoile);
                MontrerCompte();
                return;
            }
            if (s.MotDePasse)
            {
                serveurAvecMdp = s;
                mdpServeurTitre.Text = "Mot de passe de " + (s.Nom.Length > 0 ? s.Nom : s.Adresse);
                champMdpServeur.Clear();
                mdpServeurLigne.Visibility = Visibility.Visible;
                champMdpServeur.Focus();
                return;
            }
            Lancer(s, "");
        }

        void Lancer(ServeurVu s, string motDePasse)
        {
            if (motDePasse.Contains(";")) { Toast("Ce mot de passe a un « ; » : tape-le à la main dans le jeu (F8, /connect)."); return; }
            rejoindre = s.Adresse + (motDePasse.Length > 0 ? " " + motDePasse : "");
            Basculer(null, serveursVoile);
            Toast("Connexion à " + (s.Nom.Length > 0 ? s.Nom : s.Adresse) + " dès que tu es dans le monde.");
            Demarrer(Quoi.Jeu, null);
            // Pas lancé (et pas en attente d'une réponse, celle des fichiers DLSS) : le prochain lancement ne rejoint rien.
            if (proc == null && !voileOuvert) rejoindre = null;
        }

        /// --capture compte|serveurs : la page, avec des exemples (rien n'est demandé au réseau).
        void CapturerEnLigne(string vue)
        {
            if (vue == "compte") { MontrerCompte(); return; }
            compteNom = "Lucas"; compteJeton = "exemple";
            MajCompte();
            Basculer(serveursVoile, null);
            var liste = new List<ServeurVu>
            {
                new ServeurVu { Adresse = "127.0.0.1:7777", Nom = "Vice City RP", Origine = "Serveur de comptes", Drapeaux = "chr", EnLigne = 5, Max = 32, Ping = 1, Repond = true },
                new ServeurVu { Adresse = "192.168.1.20:7777", Nom = "Courses du dimanche", Origine = "Réseau local", Drapeaux = "p", EnLigne = 2, Max = 8, Ping = 3, Repond = true },
                new ServeurVu { Adresse = "82.64.10.5:7777", Nom = "Leonida libre", Origine = "Annuaire · favori", Drapeaux = "", EnLigne = 8, Max = 8, Ping = 41, Repond = true },
                new ServeurVu { Adresse = "ami.example.net:7777", Origine = "Favori" },
            };
            RemplirServeurs(liste, new List<string> { "82.64.10.5:7777", "ami.example.net:7777" });
            serveursEtat.Text = "3 serveurs en ligne sur 4. Tu joueras en tant que Lucas.";
        }

        /// Ce que le jeu reçoit pour le mode en ligne : le serveur à rejoindre, et le compte.
        void PreparerEnLigne(ProcessStartInfo si)
        {
            if (compteJeton != null && compteNom != null)
            {
                si.EnvironmentVariables["VICTORY_NET_ACCOUNT"] = compteNom;
                si.EnvironmentVariables["VICTORY_NET_TOKEN"] = compteJeton;
                si.EnvironmentVariables["VICTORY_NET_HUB"] = compteHub;
            }
            if (rejoindre != null) si.EnvironmentVariables["VICTORY_NET_AUTORUN"] = "/connect " + rejoindre;
            // Une fois : le lancement suivant, depuis le menu, ne rejoint rien de lui-même.
            rejoindre = null;
        }
    }
}
