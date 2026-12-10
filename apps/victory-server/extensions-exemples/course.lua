-- Course : un mode de jeu à points de passage, posés sur la page web de la carte.
--
-- Sur la page web : outil « Point », catégorie « course », et des noms qui se trient dans l'ordre
-- du parcours : « 1 Départ », « 2 Pont », « 3 Port », … le dernier est l'arrivée.
-- En jeu : /course pour s'inscrire, /course go pour lancer (5 s de décompte), /course quitter.
-- Chaque coureur voit son prochain point sur sa carte ; passer à moins de RAYON mètres le valide.

local RAYON = 12
local inscrits = {}     -- id -> true
local coureurs = nil    -- id -> { prochain = n, repere = id du repère, depart = secondes }
local parcours = {}

local function charger()
  parcours = map.points("course")
  table.sort(parcours, function(a, b) return a.name < b.name end)
end

local function montrer(id)
  local c = coureurs[id]
  if c.repere then unmark(c.repere) end
  local p = parcours[c.prochain]
  local dernier = c.prochain == #parcours
  c.repere = mark{ x = p.x, y = p.y, z = p.z, radius = RAYON, to = id,
                   color = dernier and "#ff3b3b" or "#ffd400",
                   label = (dernier and "Arrivée" or ("Point " .. c.prochain)) }
  player.hud(id, "course", string.format("Course : point %d / %d", c.prochain, #parcours))
end

local function finir(id, texte)
  local c = coureurs and coureurs[id]
  if not c then return end
  if c.repere then unmark(c.repere) end
  player.hud(id, "course", "")
  coureurs[id] = nil
  if texte then player.notify(id, texte, 6) end
  if next(coureurs) == nil then coureurs = nil end
end

on("start", charger)    -- au chargement, et quand la carte change sur la page web
on("leave", function(id) inscrits[id] = nil; finir(id) end)

command("course", "/course : s'inscrire · /course go : lancer · /course quitter", function(id, texte)
  local mot = string.lower(texte)
  if mot == "quitter" then
    inscrits[id] = nil
    finir(id, "Course abandonnée")
    return
  end
  if mot == "go" then
    if coureurs then return player.tell(id, "Une course est déjà en cours.") end
    charger()
    if #parcours < 2 then
      return player.tell(id, "Il faut au moins 2 points de catégorie « course » sur la carte (page web du serveur).")
    end
    if next(inscrits) == nil then return player.tell(id, "Personne n'est inscrit (/course).") end
    local partants = inscrits
    inscrits = {}
    for n = 5, 1, -1 do
      timer.after(5 - n, function() for pid in pairs(partants) do player.notify(pid, tostring(n), 1) end end)
    end
    timer.after(5, function()
      coureurs = {}
      for pid in pairs(partants) do
        if player.name(pid) then
          coureurs[pid] = { prochain = 1, depart = server.now() }
          player.notify(pid, "Partez !", 2)
          montrer(pid)
        end
      end
      if next(coureurs) == nil then coureurs = nil end
    end)
    return
  end
  inscrits[id] = true
  local n = 0
  for _ in pairs(inscrits) do n = n + 1 end
  server.say(player.name(id) .. " s'inscrit à la course (" .. n .. " inscrit(s)) : /course pour venir, /course go pour lancer.")
end)

on("tick", function()
  if not coureurs then return end
  for id, c in pairs(coureurs) do
    local pos = player.pos(id)
    local p = parcours[c.prochain]
    if pos and p and math.sqrt((pos.x - p.x) ^ 2 + (pos.y - p.y) ^ 2) <= RAYON then
      if c.prochain == #parcours then
        local temps = server.now() - c.depart
        local nom = player.name(id)
        local record = store.get("record")
        local texte = string.format("%s arrive en %.1f s", nom, temps)
        if not record or temps < record.temps then
          store.set("record", { nom = nom, temps = temps })
          texte = texte .. " : nouveau record !"
        end
        server.say(texte)
        finir(id, string.format("Arrivée : %.1f s", temps))
      else
        c.prochain = c.prochain + 1
        montrer(id)
      end
    end
  end
end)

command("record", "le record de la course", function(id)
  local r = store.get("record")
  if r then player.tell(id, string.format("Record : %s en %.1f s", r.nom, r.temps))
  else player.tell(id, "Pas encore de record.") end
end)
