-- Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
--
-- WBS MXL Bridge: track names. Tells each WBS MXL Bridge which REAPER track it is on, so its MXL flow is named
-- after the track ("REAPER 3 KICK") and carries the track number and name (user, 2026-12-14: "the track number and
-- track name to move with the MXL bridge so the MXL knows what the track is").
--
-- Why a script: a plugin is not told its track (nih-plug gives it no host track information), but REAPER can tell.
--
-- What it does, once a second, in every open project:
--   1. finds every "WBS MXL Bridge" (VST3 or CLAP) on every track;
--   2. reads the plugin's SEND flow UUID from its state ("send-flow"; the state is base64 of the plugin's JSON);
--   3. writes <MXL>/domain-wbs-plugins/<uuid>.mxl-flow/track.json: {"number", "name", "project", "app"},
--      only when it changed, and only into a flow folder the plugin has made.
-- The bridge reads track.json and rewrites its flow_def.json (label, description, "track", the tags
-- urn:x-wbs:track-number / urn:x-wbs:track-name).
--
-- Install: copy it to <REAPER resource path>/Scripts/WBS/ and add to Scripts/__startup.lua (REAPER runs it at start):
--   dofile(reaper.GetResourcePath() .. "/Scripts/WBS/wbs_mxl_bridge_tracks.lua")
-- Or run it once from Actions ▸ Load ReaScript; it keeps running until REAPER quits.
--
-- MXL root: WBS_SHM_BASE, else /dev/shm/mxl (Linux), <TMPDIR>/mxl (macOS), <TEMP>\mxl (Windows): as wbs-mxl.
-- On Linux another user may have made /dev/shm/mxl first: then it is /dev/shm/mxl-<user number>, as wbs-mxl has it.

local PERIOD = 1.0      -- seconds between passes
local UUID_TTL = 10.0   -- seconds a plugin's UUID is trusted before its state is read again

-- Linux: the shared folder when it is private (a real folder of this user, or of root that others may not write),
-- else this user's own beside it. nil while there is none. Why: a link another user left there would have this script
-- write over any file of this user's.
local linux_root_found = nil
local function linux_root()
  if linux_root_found then return linux_root_found end
  local function output_of(command)
    local pipe = io.popen(command .. " 2>/dev/null")
    if not pipe then return "" end
    local output = pipe:read("*a") or ""
    pipe:close()
    return output
  end
  local user = output_of("id -u"):match("%d+")
  if not user then return nil end
  for _, folder in ipairs({ "/dev/shm/mxl", "/dev/shm/mxl-" .. user }) do
    -- stat does not follow a link: a link is reported as a link
    local owner, mode, kind = output_of("LC_ALL=C stat -c '%u %a %F' " .. folder):match("(%d+) (%d+) ([%a ]+)")
    if not owner then return nil end -- not made yet: no flow is in it, look again later
    local others_may_write = math.floor(tonumber(mode) % 10 / 2) % 2 == 1
    if kind == "directory" and (owner == user or (owner == "0" and not others_may_write)) then
      linux_root_found = folder
      return folder
    end
  end
  return nil
end

local function mxl_root()
  local env = os.getenv("WBS_SHM_BASE")
  if env and env ~= "" then return env end
  local os_name = reaper.GetOS()
  if os_name:match("^Win") then
    return (os.getenv("TEMP") or os.getenv("TMP") or "C:\\Windows\\Temp") .. "\\mxl"
  elseif os_name:match("^OSX") or os_name:match("^mac") then
    local t = os.getenv("TMPDIR") or "/tmp/"
    if t:sub(-1) ~= "/" then t = t .. "/" end
    return t .. "mxl"
  end
  return linux_root()
end

local SEP = package.config:sub(1, 1)
local function domain_folder()
  local root = mxl_root()
  return root and (root .. SEP .. "domain-wbs-plugins" .. SEP)
end

-- base64 (the plugin state REAPER hands out)
local B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
local B64I = {}
for i = 1, #B64 do B64I[B64:sub(i, i)] = i - 1 end
local function unbase64(s)
  s = s:gsub("[^%w%+/]", "")
  local out, bits, n = {}, 0, 0
  for i = 1, #s do
    bits = bits * 64 + B64I[s:sub(i, i)]
    n = n + 6
    if n >= 8 then
      n = n - 8
      local b = math.floor(bits / (2 ^ n)) % 256
      out[#out + 1] = string.char(b)
      bits = bits % (2 ^ n)
    end
  end
  return table.concat(out)
end

local U = "%x%x%x%x%x%x%x%x%-%x%x%x%x%-%x%x%x%x%-%x%x%x%x%-%x%x%x%x%x%x%x%x%x%x%x%x"

-- the SEND flow UUID in a bridge's state, or nil
local function send_flow(track, fx)
  for _, key in ipairs({ "vst_chunk", "clap_chunk" }) do
    local ok, chunk = reaper.TrackFX_GetNamedConfigParm(track, fx, key)
    if ok and chunk and chunk ~= "" then
      local state = unbase64(chunk)
      local id = state:match('send%-flow"%s*:%s*"\\"(' .. U .. ')')
      if id then return id end
    end
  end
  return nil
end

local function json_text(s)
  return '"' .. s:gsub('[%c"\\]', function(c)
    if c == '"' then return '\\"' elseif c == "\\" then return "\\\\" end
    return string.format("\\u%04x", c:byte())
  end) .. '"'
end

local function read_file(path)
  local f = io.open(path, "rb")
  if not f then return nil end
  local s = f:read("a")
  f:close()
  return s
end

local function exists(path)
  local f = io.open(path, "rb")
  if f then f:close() return true end
  return false
end

local uuids = {}   -- FX GUID -> {id, at}

local function pass()
  local now = reaper.time_precise()
  local k = 0
  while true do
    local proj, file = reaper.EnumProjects(k)
    if not proj then break end
    local project = (file or ""):match("([^/\\]+)%.[Rr][Pp][Pp]$") or ""
    for i = 0, reaper.CountTracks(proj) - 1 do
      local tr = reaper.GetTrack(proj, i)
      for j = 0, reaper.TrackFX_GetCount(tr) - 1 do
        local _, fxname = reaper.TrackFX_GetFXName(tr, j)
        if fxname:find("WBS MXL Bridge", 1, true) then
          local guid = reaper.TrackFX_GetFXGUID(tr, j) or (tostring(tr) .. j)
          local c = uuids[guid]
          if not c or now - c.at > UUID_TTL then
            c = { id = send_flow(tr, j), at = now }
            uuids[guid] = c
          end
          local domain = c.id and domain_folder()
          local dir = domain and (domain .. c.id .. ".mxl-flow" .. SEP)
          if dir and exists(dir .. "flow_def.json") then
            local number = math.floor(reaper.GetMediaTrackInfo_Value(tr, "IP_TRACKNUMBER"))
            local _, name = reaper.GetSetMediaTrackInfo_String(tr, "P_NAME", "", false)
            local body = string.format('{"number":%d,"name":%s,"project":%s,"app":"REAPER"}\n',
              number, json_text(name or ""), json_text(project))
            local path = dir .. "track.json"
            if read_file(path) ~= body then
              local tmp = path .. ".new"
              local f = io.open(tmp, "wb")
              if f then
                f:write(body)
                f:close()
                os.rename(tmp, path)
              end
            end
          end
        end
      end
    end
    k = k + 1
  end
end

local last = -PERIOD
local function loop()
  local now = reaper.time_precise()
  if now - last >= PERIOD then
    last = now
    pass()
  end
  reaper.defer(loop)
end

loop()
