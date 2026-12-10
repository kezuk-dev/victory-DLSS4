-- Zones : annonce à l'écran l'entrée et la sortie des zones de la carte (page web du serveur).
-- Une zone de catégorie « sure » rappelle en plus qu'on y est en sécurité ;
-- une de catégorie « interdite » prévient l'administrateur dans la console du serveur.

on("enter", function(id, zone)
  if zone.category == "sure" then
    player.notify(id, zone.name .. " : zone sûre", 4)
  else
    player.notify(id, zone.name, 3)
  end
  if zone.category == "interdite" then
    log(player.name(id) .. " entre dans la zone interdite « " .. zone.name .. " »")
  end
end)

on("exit", function(id, zone)
  if zone.category == "sure" then
    player.notify(id, "Tu quittes la zone sûre", 3)
  end
end)
