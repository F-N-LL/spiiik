-- spiiik: recuerda por dónde ibas en cada canción.
--
-- Usa el "watch later" de mpv (solo la posición, ver --watch-later-options=start).
-- Se guarda solo al pausar y al cerrar spiiik; saltar de canción no guarda
-- nada (se conserva lo último que pausaste). Si la canción termina se borra,
-- para que la próxima vez empiece desde el principio.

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
