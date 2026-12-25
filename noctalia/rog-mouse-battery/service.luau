--!nonstrict
-- Runs `rogctl watch --json --device ...` and publishes each line to shared
-- state under "status" for the bar widget, always as `{ devices = {...},
-- pid = ... }` (or `error`): a list of the statuses to show, empty while
-- nothing is connected. Also sends each low-battery notification when rogctl
-- flags one (`notify_low`), here rather than in the widget so it fires once no
-- matter how many bars show the widget.

local battery = require("./battery.luau")

local STATUS_KEY = "status"
local REFRESH_KEY = "refresh"
-- The stream's shell prints this, then rogctl's exit status, when rogctl exits.
local EXIT_MARKER = "rog-mouse-battery:exited "
-- How long to wait before starting rogctl again after it exits on its own.
local RESTART_SECONDS = 10

local streaming = false
local lastStatus = nil
-- The settings the running rogctl was started with, and its binary: refresh
-- and stop go through the same one, so a wrapper's pid means the same there.
local streamSettings = nil
local streamBinary = nil
-- Set while rogctl is being stopped to apply new settings.
local restarting = false
-- Settings `rogctl stop` failed to apply (an older rogctl has no `stop`): not
-- tried again until they change, so a failure is logged once, not every update.
local stopFailedFor = nil
local exitedAt = 0

local function shellQuote(value)
  return "'" .. tostring(value):gsub("'", "'\\''") .. "'"
end

-- Always whole numbers in the manifest's ranges: they go into a shell command,
-- since runStream takes no argv array.
local function interval()
  local secs = math.floor(tonumber(noctalia.getConfig("interval")) or 60)
  return math.clamp(secs, 5, 600)
end

-- Passed to `--device`: all, mouse or keyboard.
local function device()
  local value = noctalia.getConfig("device")
  if value == "mouse" or value == "keyboard" then
    return value
  end
  return "all"
end

local function lowThreshold()
  local pct = math.floor(tonumber(noctalia.getConfig("low_threshold")) or 20)
  return math.clamp(pct, 0, 100)
end

-- A cleared field is "", which Luau counts as true, so `or` alone keeps it.
local function binaryName()
  local binary = noctalia.getConfig("binary")
  if type(binary) ~= "string" or binary == "" then
    return "rogctl"
  end
  return binary
end

local function currentSettings()
  return binaryName() .. "\n" .. device() .. "\n" .. tostring(interval()) .. "\n" .. tostring(lowThreshold())
end

local function publish(status)
  status.received = os.time()
  lastStatus = status
  noctalia.state.set(STATUS_KEY, status)
end

local function publishError(message)
  publish({ devices = {}, error = message })
end

-- `--device all` prints `{ devices, pid }`; mouse or keyboard one status, which
-- is left out of the list while disconnected.
local function report(line)
  if line.devices ~= nil then
    return line
  end
  local devices = {}
  if line.state ~= "disconnected" then
    devices = { line }
  end
  return { devices = devices, pid = line.pid }
end

-- Forward declaration: handleLine restarts the stream, startStream reads lines.
local startStream

local function handleLine(line)
  if line:sub(1, #EXIT_MARKER) == EXIT_MARKER then
    streaming = false
    if restarting then
      restarting = false
      startStream()
      return
    end
    exitedAt = os.time()
    local code = line:sub(#EXIT_MARKER + 1)
    -- The shell's 127 and 126: a path that doesn't exist, or can't be run.
    local key = (code == "127" or code == "126") and "error.launch_failed" or "error.exited"
    publishError(noctalia.tr(key, { binary = streamBinary, code = code }))
    return
  end
  local decoded, err = noctalia.json.decode(line)
  if type(decoded) ~= "table" then
    noctalia.log("rog-mouse-battery: bad line from rogctl: " .. tostring(err))
    return
  end
  local status = report(decoded)
  publish(status)
  for _, s in ipairs(status.devices) do
    if s.notify_low then
      -- Solaar's format: the device name as the title, its battery line as the body.
      noctalia.notify(s.device or noctalia.tr("tooltip." .. (s.kind or "mouse")), battery.line(s))
    end
  end
end

function startStream()
  local binary = binaryName()
  exitedAt = os.time()
  -- Forget the last rogctl's pid: until the new one prints a line, there's
  -- nothing to signal.
  lastStatus = nil
  streamSettings = currentSettings()
  streamBinary = binary
  stopFailedFor = nil
  if not noctalia.commandExists(binary) and not binary:find("/") then
    publishError(noctalia.tr("error.missing_binary", { binary = binary }))
    return
  end
  local script = shellQuote(binary)
    .. " watch --json --device "
    .. device()
    .. " --interval "
    .. tostring(interval())
    .. " --low-threshold "
    .. tostring(lowThreshold())
    .. "; echo "
    .. shellQuote(EXIT_MARKER)
    .. '"$?"'
  -- Noctalia runs streams as `sh -c "exec <cmd>"`, which would replace the
  -- shell with rogctl and skip the echo, so the script gets its own shell.
  streaming = noctalia.runStream("sh -c " .. shellQuote(script), handleLine)
  if not streaming then
    publishError(noctalia.tr("error.launch_failed", { binary = binary }))
  end
end

-- `rogctl refresh` makes the running rogctl read the devices now. It reports its
-- pid in each line since runStream doesn't; rogctl signals it only if it's a
-- `rogctl watch`, unlike `kill`.
local function refreshNow()
  local pid = lastStatus and lastStatus.pid
  -- While restarting, the pid is the rogctl being stopped.
  if streaming and not restarting and pid ~= nil then
    noctalia.runAsync({ streamBinary, "refresh", tostring(pid) })
  end
end

noctalia.state.watch(REFRESH_KEY, function()
  refreshNow()
end)

-- Start rogctl again once the exit marker says it has stopped. Silence alone
-- isn't enough: rogctl's sleep pauses across suspend, so restarting a quiet one
-- would leave two running.
--
-- Noctalia 5.3 restarts this service when a setting changes, which ends the
-- stream. A plugin can't stop a stream itself, so for a Noctalia that doesn't,
-- this also polls the settings, and when they change stops rogctl with `rogctl
-- stop` and the pid it reports; the exit marker then starts it again with the
-- new ones.
function update()
  noctalia.setUpdateInterval(2000)
  if not streaming then
    if os.time() - exitedAt >= RESTART_SECONDS then
      startStream()
    end
  elseif not restarting then
    local settings = currentSettings()
    local pid = lastStatus and lastStatus.pid
    if settings ~= streamSettings and settings ~= stopFailedFor and pid ~= nil then
      restarting = true
      noctalia.runAsync({ streamBinary, "stop", tostring(pid) }, function(result)
        -- Not stopped: keep the running rogctl until the settings change again.
        if result.exitCode ~= 0 then
          noctalia.log("rog-mouse-battery: rogctl stop failed: " .. tostring(result.stderr))
          stopFailedFor = settings
          restarting = false
        end
      end)
    end
  end
end

startStream()
