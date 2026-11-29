-- spiiik: script que mpv carga al arrancar. Lo comparten la ventana y los
-- comandos de Waybar (`script-message spiiik-...`).

---------------------------------------------------------------- posiciones
-- Recuerda por dónde ibas en cada canción con el "watch later" de mpv (solo
-- la posición, ver --watch-later-options=start). Se guarda solo al pausar y
-- al cerrar spiiik; saltar de canción no guarda nada (se conserva lo último
-- que pausaste). Si la canción termina se borra, para empezar de cero.

local function save()
    local pos = mp.get_property_number("time-pos")
    local dur = mp.get_property_number("duration")
    if not pos then
        return
    end
    if pos > 5 and dur and pos < dur - 10 then
        mp.command("write-watch-later-config")
    else
        mp.command("delete-watch-later-config")
    end
end

mp.observe_property("pause", "bool", function(_, paused)
    if paused then
        save()
    end
end)

-- Cerrar spiiik (Mod+Q o desde Waybar) manda este mensaje antes de salir.
mp.register_script_message("spiiik-save", save)

-- Al dejar una canción solo se actúa si ha llegado al final.
mp.add_hook("on_unload", 50, function()
    local pos = mp.get_property_number("time-pos")
    local dur = mp.get_property_number("duration")
    if pos and dur and pos >= dur - 10 then
        mp.command("delete-watch-later-config")
    end
end)

---------------------------------------------------------------- anterior / siguiente
-- Si el vídeo tiene capítulos (mixes, álbumes en un solo vídeo) se salta entre
-- capítulos; al acabarse, entre canciones de la cola. "Anterior" con más de
-- 3 s reproducidos vuelve al principio del capítulo o de la canción.

local RESTART_AFTER = 3

local function has_next_track()
    local pos = mp.get_property_number("playlist-pos", -1)
    local count = mp.get_property_number("playlist-count", 0)
    return pos >= 0 and pos + 1 < count
end

local function go_next()
    local chapters = mp.get_property_number("chapters", 0)
    local chapter = mp.get_property_number("chapter")
    if chapters > 0 and chapter and chapter < chapters - 1 then
        mp.set_property_number("chapter", chapter + 1)
    elseif has_next_track() then
        mp.command("playlist-next")
    end
end

local function go_prev()
    local t = mp.get_property_number("time-pos", 0)
    local chapters = mp.get_property_number("chapters", 0)
    local chapter = mp.get_property_number("chapter")
    local pos = mp.get_property_number("playlist-pos", -1)

    if chapters > 0 and chapter and chapter >= 0 then
        local start = mp.get_property_number("chapter-list/" .. chapter .. "/time", 0)
        if t - start > RESTART_AFTER then
            mp.commandv("seek", start, "absolute")
            return
        elseif chapter > 0 then
            mp.set_property_number("chapter", chapter - 1)
            return
        end
    elseif t > RESTART_AFTER then
        mp.commandv("seek", 0, "absolute")
        return
    end

    if pos > 0 then
        mp.command("playlist-prev")
    else
        mp.commandv("seek", 0, "absolute")
    end
end

mp.register_script_message("spiiik-next", go_next)
mp.register_script_message("spiiik-prev", go_prev)
