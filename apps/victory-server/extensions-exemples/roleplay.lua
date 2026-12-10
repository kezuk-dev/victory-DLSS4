-- Roleplay : ton personnage (/personnage Prénom Nom âge), chat de proximité, /me /do /ooc,
-- métiers et argent gardés entre deux parties, affichés en permanence à l'écran (lignes de HUD).
-- Une fois le personnage créé, c'est lui qui parle (Prénom_Nom) dans le chat proche et les /me.
--
-- Les réglages ci-dessous peuvent être changés, puis « reload » dans la console du serveur.

local PORTEE_CHAT = 30        -- mètres : on n'entend que les joueurs proches (0 : tout le monde)
local ARGENT_DEPART = 500     -- ce qu'un nouveau joueur reçoit
local SALAIRE = 50            -- versé toutes les 10 minutes à ceux qui ont un métier
local METIERS = { "chômeur", "taxi", "mécano", "police", "médecin", "livreur", "dealer" }

local function cle(id) return "joueur." .. player.key(id) end

local function fiche(id)
  local f = store.get(cle(id))
  if not f then
    f = { argent = ARGENT_DEPART, metier = "chômeur" }
    store.set(cle(id), f)
  end
  return f
end

local function garder(id, f) store.set(cle(id), f) end

-- Le nom de son personnage (Prénom_Nom), sinon son pseudo.
local function nom_rp(id)
  local f = fiche(id)
  if f.prenom then return f.prenom .. "_" .. f.nom end
  return player.name(id)
end

local function affiche(id)
  local f = fiche(id)
  if f.prenom then
    player.hud(id, "perso", string.format("%s %s · %d ans", f.prenom, f.nom, f.age))
  end
  player.hud(id, "metier", "Métier : " .. f.metier)
  player.hud(id, "argent", string.format("Argent : %d $", f.argent))
end

-- Ceux qui sont là au chargement (après un « reload ») et ceux qui arrivent.
on("start", function() for _, id in ipairs(player.list()) do affiche(id) end end)
on("join", function(id)
  affiche(id)
  if not fiche(id).prenom then
    player.tell(id, "Crée ton personnage : /personnage <prénom> <nom> <âge>")
  end
end)

-- Une majuscule au début, le reste en minuscules ; lettres, tirets et apostrophes seulement.
local function propre(mot)
  mot = (mot or ""):gsub("[^%a\128-\255'%-]", "")
  if mot == "" or #mot > 20 then return nil end
  return mot:sub(1, 1):upper() .. mot:sub(2):lower()
end

command("personnage", "créer ton personnage : /personnage <prénom> <nom> <âge> (sans rien : ta fiche)", function(id, texte, mots)
  local f = fiche(id)
  if texte == "" then
    if not f.prenom then return player.tell(id, "Pas encore de personnage : /personnage <prénom> <nom> <âge>") end
    return player.tell(id, string.format("%s %s, %d ans, %s, %d $.", f.prenom, f.nom, f.age, f.metier, f.argent))
  end
  local prenom, nom, age = propre(mots[1]), propre(mots[2]), tonumber(mots[3] or "")
  if not prenom or not nom or not age or age ~= math.floor(age) or age < 16 or age > 99 then
    return player.tell(id, "Usage : /personnage <prénom> <nom> <âge de 16 à 99>, par exemple /personnage Jean Dupont 32")
  end
  f.prenom, f.nom, f.age = prenom, nom, age
  garder(id, f)
  -- Le jeu garde les lignes dans l'ordre où elles arrivent : la fiche passe en tête.
  player.hud(id, "metier", "")
  player.hud(id, "argent", "")
  affiche(id)
  player.notify(id, "Te voici : " .. prenom .. " " .. nom .. ", " .. age .. " ans", 5)
  log(player.name(id) .. " joue " .. prenom .. " " .. nom .. " (" .. age .. " ans)")
end)

-- Le chat ordinaire ne va qu'aux joueurs proches : « false » empêche l'envoi à tous.
on("chat", function(id, texte)
  if PORTEE_CHAT <= 0 then return true end
  local proches = player.near(id, PORTEE_CHAT)
  table.insert(proches, id)
  player.chat(id, texte, proches, nom_rp(id))
  log(nom_rp(id) .. " (proche) : " .. texte)
  return false
end)

command("me", "une action de ton personnage : /me ouvre la portière", function(id, texte)
  if texte == "" then return player.tell(id, "Usage : /me <action>") end
  local proches = player.near(id, PORTEE_CHAT > 0 and PORTEE_CHAT or 100000)
  table.insert(proches, id)
  player.chat(id, "* " .. nom_rp(id):gsub("_", " ") .. " " .. texte, proches, nom_rp(id))
end)

command("do", "décrire la scène : /do la voiture fume", function(id, texte)
  if texte == "" then return player.tell(id, "Usage : /do <description>") end
  local proches = player.near(id, PORTEE_CHAT > 0 and PORTEE_CHAT or 100000)
  table.insert(proches, id)
  player.chat(id, "* " .. texte .. " (" .. nom_rp(id):gsub("_", " ") .. ")", proches, nom_rp(id))
end)

command("ooc", "un message hors-rôle à tout le serveur", function(id, texte)
  if texte == "" then return player.tell(id, "Usage : /ooc <message>") end
  player.chat(id, "(( " .. texte .. " ))", player.list())
end)

command("metier", "choisir un métier : /metier taxi (sans rien : la liste)", function(id, texte)
  local voulu = string.lower(texte)
  for _, m in ipairs(METIERS) do
    if m == voulu then
      local f = fiche(id)
      f.metier = m
      garder(id, f)
      affiche(id)
      player.notify(id, "Tu es maintenant " .. m, 4)
      return
    end
  end
  player.tell(id, "Métiers : " .. table.concat(METIERS, ", "))
end)

command("argent", "ton argent", function(id)
  player.tell(id, string.format("Tu as %d $.", fiche(id).argent))
end)

command("payer", "donner de l'argent : /payer <pseudo> <montant> (à moins de 5 m)", function(id, _, mots)
  local cible = mots[1] and player.find(mots[1])
  local montant = tonumber(mots[2] or "")
  if not cible or not montant or montant <= 0 or montant ~= math.floor(montant) then
    return player.tell(id, "Usage : /payer <pseudo> <montant entier>")
  end
  if cible == id then return player.tell(id, "Pas à toi-même.") end
  local d = player.distance(id, cible)
  if not d or d > 5 then return player.tell(id, "Approche-toi de " .. player.name(cible) .. " (5 m).") end
  local moi, lui = fiche(id), fiche(cible)
  if moi.argent < montant then return player.tell(id, "Pas assez d'argent.") end
  moi.argent = moi.argent - montant
  lui.argent = lui.argent + montant
  garder(id, moi); garder(cible, lui)
  affiche(id); affiche(cible)
  player.tell(cible, player.name(id) .. string.format(" te donne %d $.", montant))
  player.tell(id, string.format("Tu donnes %d $ à ", montant) .. player.name(cible) .. ".")
end)

-- Le salaire.
timer.every(600, function()
  for _, id in ipairs(player.list()) do
    local f = fiche(id)
    if f.metier ~= "chômeur" then
      f.argent = f.argent + SALAIRE
      garder(id, f)
      affiche(id)
      player.notify(id, string.format("Salaire de %s : +%d $", f.metier, SALAIRE), 4)
    end
  end
end)
