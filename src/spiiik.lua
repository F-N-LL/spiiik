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

---------------------------------------------------------------- carga rápida
-- Sacar el stream de YouTube con yt-dlp cuesta ~2 s; abrirlo después, ~0,1 s.
-- Así que: (1) si la ventana ya lo resolvió (vídeo suelto) nos lo pasa con
-- `spiiik-direct` y mpv no vuelve a llamar a yt-dlp; (2) mientras suena una
-- canción se resuelven las dos siguientes, y saltar a ellas es instantáneo.
-- La precarga espera a que la canción lleve unos segundos sonando y va de una
-- en una con prioridad baja, para no competir con el audio al empezar.
-- Si algo falla, el ytdl_hook de mpv se encarga como siempre.

local utils = require("mp.utils")

local PREFETCH_DELAY = 2 -- segundos de reproducción antes de precargar

local direct = {}  -- ruta en la cola -> {url, title, chapters, headers}
local pending = {} -- ruta -> funciones a llamar cuando termine yt-dlp
local chapters_next = nil
local used = nil -- ruta abierta con un stream de la caché
local prefetch_timer = nil

local function parse(json)
    local v = utils.parse_json(json or "")
    if type(v) ~= "table" or type(v.url) ~= "string" then
        return nil
    end
    local chapters = {}
    for _, c in ipairs(type(v.chapters) == "table" and v.chapters or {}) do
        chapters[#chapters + 1] = { time = c.start_time or 0, title = c.title or "" }
    end
    return { url = v.url, title = v.title, chapters = chapters, headers = v.http_headers }
end

-- Las URLs de googlevideo caducan (?expire=...); con menos de 10 min, no valen.
local function fresh(info)
    local expire = tonumber(info.url:match("[?&/]expire[=/](%d+)"))
    return not expire or expire - os.time() > 600
end

-- Solo YouTube (y búsquedas): el resto de webs las sigue llevando ytdl_hook.
local function ytdl_target(path)
    if path:find("^ytdl://") then
        return path:sub(8)
    end
    if path:find("^https?://[%w%.]*youtube%.com/") or path:find("^https?://youtu%.be/") then
        return path
    end
end

-- `background`: precarga, con prioridad baja (nice).
local function resolve(path, done, background)
    if pending[path] then
        if done then
            table.insert(pending[path], done)
        end
        return
    end
    local target = ytdl_target(path)
    if not target then
        if done then
            done()
        end
        return
    end
    pending[path] = { done }
    local args = { "yt-dlp", "-j", "--no-warnings", "--no-playlist",
                   "-f", mp.get_property("ytdl-format", "ba/b"), target }
    if background then
        table.insert(args, 1, "nice")
        table.insert(args, 2, "-n15")
    end
    mp.command_native_async({
        name = "subprocess",
        args = args,
        capture_stdout = true,
        capture_stderr = true,
        playback_only = false,
    }, function(ok, res)
        if ok and res.status == 0 then
            direct[path] = parse(res.stdout)
        end
        local callbacks = pending[path]
        pending[path] = nil
        for _, cb in ipairs(callbacks) do
            cb()
        end
    end)
end

mp.register_script_message("spiiik-direct", function(path, json)
    direct[path] = parse(json)
end)

-- Resuelve las dos siguientes de la cola, de una en una.
local function prefetch()
    local pos = mp.get_property_number("playlist-pos", -1)
    local count = mp.get_property_number("playlist-count", 0)
    for i = math.max(pos, 0) + 1, math.min(pos + 2, count - 1) do
        local path = mp.get_property("playlist/" .. i .. "/filename")
        local info = path and direct[path]
        if path and ytdl_target(path) and not (info and fresh(info)) then
            if not pending[path] then
                resolve(path, prefetch, true)
            end
            return
        end
    end
end

local function prefetch_later()
    if prefetch_timer then
        prefetch_timer:kill()
    end
    prefetch_timer = mp.add_timeout(PREFETCH_DELAY, prefetch)
end

-- La ventana ha reordenado la cola (aleatorio): preparar las nuevas siguientes.
mp.register_script_message("spiiik-prefetch", function()
    if mp.get_property_number("playlist-pos", -1) >= 0 then
        prefetch_later()
    end
end)

local function use(path, info)
    used = path
    mp.set_property("stream-open-filename", info.url)
    if info.title then
        mp.set_property("file-local-options/force-media-title", info.title)
    end
    if type(info.headers) == "table" then
        local fields = {}
        for k, v in pairs(info.headers) do
            fields[#fields + 1] = k .. ": " .. v
        end
        mp.set_property_native("file-local-options/http-header-fields", fields)
    end
    -- Los capítulos solo para vídeos pegados (mixes, álbumes en un vídeo). En
    -- búsquedas (Spotify) suelen ser "intro/estribillo" y ⏭ debe cambiar de canción.
    if not path:find("^ytdl://") then
        chapters_next = info.chapters
    end
end

-- Antes que ytdl_hook (prioridad 10).
mp.add_hook("on_load", 9, function(hook)
    chapters_next = nil
    used = nil
    if prefetch_timer then
        prefetch_timer:kill()
    end
    local path = mp.get_property("path", "")
    local info = direct[path]
    if info and fresh(info) then
        return use(path, info)
    end
    if not ytdl_target(path) then
        return
    end
    -- La resolvemos nosotros (o esperamos a la precarga que ya está en marcha).
    -- Si mientras tanto se pide otra canción, se deja de esperar en el acto.
    hook:defer()
    local pos = mp.get_property_number("playlist-pos")
    local finished = false
    local watch
    local function finish()
        if not finished then
            finished = true
            mp.unobserve_property(watch)
            hook:cont()
        end
    end
    watch = function(_, now)
        if now ~= pos then
            finish()
        end
    end
    mp.observe_property("playlist-pos", "number", watch)
    resolve(path, function()
        if not finished then
            local got = direct[path]
            if got then
                use(path, got)
            end
            finish()
        end
    end)
end)

-- Los capítulos de YouTube vienen de yt-dlp, no del archivo de audio.
mp.add_hook("on_preloaded", 50, function()
    if chapters_next and #chapters_next > 0 then
        mp.set_property_native("chapter-list", chapters_next)
    end
    chapters_next = nil
end)

-- Ya suena: precargar las siguientes dentro de unos segundos.
mp.register_event("file-loaded", prefetch_later)

-- Al añadir canciones a la cola, lo mismo.
mp.observe_property("playlist-count", "number", function()
    if mp.get_property_number("playlist-pos", -1) >= 0 then
        prefetch_later()
    end
end)

-- Si un stream guardado falla (caducado antes de tiempo), se olvida: la
-- próxima vez esa canción se vuelve a resolver.
mp.register_event("end-file", function(e)
    if e.reason == "error" and used then
        direct[used] = nil
    end
    used = nil
end)

-- ---------------------------------------------------------------- historial
-- Cada canción que suena al menos HEARD_AFTER segundos se apunta (una línea
-- JSON) en $XDG_RUNTIME_DIR/spiiik/played.log. La ventana lo recoge y lo pasa
-- al historial de library.json; así cuenta también lo que suena minimizado.
-- Saltarse una canción a los pocos segundos no la apunta.

local HEARD_AFTER = 10
local played_log = (os.getenv("XDG_RUNTIME_DIR") or "/tmp") .. "/spiiik/played.log"
local heard_path = nil
local heard_timer

heard_timer = mp.add_periodic_timer(1, function()
    if mp.get_property("path") ~= heard_path then
        return heard_timer:kill()
    end
    if (mp.get_property_number("playback-time") or 0) < HEARD_AFTER then
        return
    end
    heard_timer:kill()
    local f = io.open(played_log, "a")
    if f then
        f:write(utils.format_json({ target = heard_path, at = os.time() }) .. "\n")
        f:close()
    end
end)
heard_timer:kill()

mp.register_event("file-loaded", function()
    heard_path = mp.get_property("path")
    heard_timer:resume()
end)

mp.register_event("end-file", function()
    heard_timer:kill()
end)
