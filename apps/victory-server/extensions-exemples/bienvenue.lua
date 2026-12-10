-- Bienvenue : un message à chaque arrivée, et quelques commandes simples pour tous.
-- Une extension est un fichier .lua dans le dossier « extensions » du serveur ;
-- « reload » dans la console du serveur (ou le bouton de la page web) la recharge.

on("join", function(id)
  local nom = player.name(id)
  player.notify(id, "Bienvenue sur " .. server.name .. ", " .. nom .. " !", 6)
  player.tell(id, "Tape /help dans la console (F8) pour voir les commandes du serveur.")
end)

command("joueurs", "qui est connecté et à quelle distance de toi", function(id)
  local liste = player.list()
  player.tell(id, #liste .. " joueur(s) connecté(s) :")
  for _, autre in ipairs(liste) do
    local d = player.distance(id, autre)
    local loin = d and string.format(" à %.0f m", d) or ""
    if autre == id then loin = " (toi)" end
    player.tell(id, "  " .. player.name(autre) .. loin)
  end
end)

command("heure", "l'heure du serveur", function(id)
  player.tell(id, "Il est " .. server.clock() .. " sur le serveur.")
end)

command("rejoindre", "te téléporte près d'un joueur : /rejoindre <pseudo>", function(id, texte)
  local cible = player.find(texte)
  if not cible or cible == id then
    player.tell(id, "Usage : /rejoindre <pseudo d'un autre joueur>")
    return
  end
  local p = player.pos(cible)
  if not p then
    player.tell(id, player.name(cible) .. " n'a pas encore de position.")
    return
  end
  player.teleport(id, p.x + 2, p.y + 2, p.z, p.heading)
  player.tell(cible, player.name(id) .. " te rejoint.")
end)
