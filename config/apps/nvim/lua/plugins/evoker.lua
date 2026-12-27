-- Opt-in lazy.nvim / LazyVim integration for Evoker Shell.
-- Activates the dynamic `evoker` colorscheme + lualine theme ONLY when Evoker Shell
-- is active (IPC socket or theme-active flag, or `vim.g.evoker_force = true`), and
-- hot-reloads colors live whenever `~/.cache/evoker/palette.json` changes.

local function evoker_is_active()
  if vim.g.evoker_force == true then
    return true
  end
  local state_home = vim.env.XDG_STATE_HOME
  local state_dir = (state_home and state_home ~= "") and (state_home .. "/evoker")
    or vim.fn.expand("~/.local/state/evoker")
  if vim.fn.filereadable(state_dir .. "/apps/nvim") ~= 1 then
    return false
  end
  local runtime = vim.env.XDG_RUNTIME_DIR or "/tmp"
  local rt_dir = runtime .. "/evoker"
  local sock = rt_dir .. "/ipc.sock"
  local pid_path = rt_dir .. "/pid"
  if vim.fn.filereadable(pid_path) == 1 then
    local ok, lines = pcall(vim.fn.readfile, pid_path)
    local pid = (ok and lines and lines[1] or ""):gsub("%s+", "")
    if pid:match("^%d+$") and vim.fn.filereadable("/proc/" .. pid .. "/cmdline") == 1 then
      return vim.fn.getftype(sock) == "socket"
    end
    return false
  end
  if vim.fn.getftype(sock) == "socket" then
    return true
  end
  return vim.fn.filereadable(state_dir .. "/theme-active") == 1
end

local function is_light_hex(hex)
  local c = (hex or ""):gsub("^#", "")
  if #c ~= 6 then
    return false
  end
  local r = tonumber(c:sub(1, 2), 16) or 0
  local g = tonumber(c:sub(3, 4), 16) or 0
  local b = tonumber(c:sub(5, 6), 16) or 0
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) > 128
end

local function evoker_lualine_theme()
  local ok, mod = pcall(dofile, vim.fn.stdpath("config") .. "/colors/evoker.lua")
  local p = (ok and mod and mod.palette and mod.palette()) or {
    bg = "#11161D",
    surface = "#171F29",
    chip_bg = "#0A0E14",
    border = "#2C3B4B",
    fg = "#E6EDF3",
    muted = "#7D93A8",
    accent1 = "#5FC3D9",
    accent2 = "#5CC9A7",
  }
  local on_acc1 = is_light_hex(p.accent1) and "#11161D" or "#F4F7FA"
  local on_acc2 = is_light_hex(p.accent2) and "#11161D" or "#F4F7FA"
  return {
    normal = {
      a = { fg = on_acc1, bg = p.accent1, gui = "bold" },
      b = { fg = p.fg, bg = p.surface },
      c = { fg = p.muted, bg = p.chip_bg },
    },
    insert = {
      a = { fg = on_acc2, bg = p.accent2, gui = "bold" },
      b = { fg = p.fg, bg = p.surface },
    },
    visual = {
      a = { fg = p.bg, bg = "#C678DD", gui = "bold" },
      b = { fg = p.fg, bg = p.surface },
    },
    replace = {
      a = { fg = p.bg, bg = "#E06C75", gui = "bold" },
      b = { fg = p.fg, bg = p.surface },
    },
    command = {
      a = { fg = p.bg, bg = "#E5C07B", gui = "bold" },
      b = { fg = p.fg, bg = p.surface },
    },
    inactive = {
      a = { fg = p.muted, bg = p.chip_bg },
      b = { fg = p.muted, bg = p.chip_bg },
      c = { fg = p.muted, bg = p.chip_bg },
    },
  }
end

local function cache_dir_path()
  local cache = vim.env.XDG_CACHE_HOME
  if cache and cache ~= "" then
    return cache .. "/evoker"
  end
  return vim.fn.expand("~/.cache/evoker")
end

local function start_evoker_watcher()
  if _G._evoker_palette_watcher then
    return
  end
  local uv = vim.uv or vim.loop
  if not uv or not uv.new_fs_event then
    return
  end
  local dir = cache_dir_path()
  if vim.fn.isdirectory(dir) == 0 then
    return
  end
  local handle = uv.new_fs_event()
  if not handle then
    return
  end
  local timer = uv.new_timer()
  _G._evoker_palette_watcher = { handle = handle, timer = timer }
  handle:start(dir, {}, function(err, fname)
    if err or not fname or fname ~= "palette.json" then
      return
    end
    timer:stop()
    timer:start(
      120,
      0,
      vim.schedule_wrap(function()
        if evoker_is_active() and vim.g.colors_name == "evoker" then
          pcall(vim.cmd, "colorscheme evoker")
          local ok_ll, lualine = pcall(require, "lualine")
          if ok_ll then
            local cfg = lualine.get_config()
            cfg.options = cfg.options or {}
            cfg.options.theme = evoker_lualine_theme()
            pcall(lualine.setup, cfg)
          end
        end
      end)
    )
  end)
end

if not evoker_is_active() then
  return {}
end

vim.api.nvim_create_autocmd("VimEnter", {
  callback = start_evoker_watcher,
})

return {
  {
    "LazyVim/LazyVim",
    optional = true,
    opts = {
      colorscheme = "evoker",
    },
  },
  {
    "nvim-lualine/lualine.nvim",
    optional = true,
    opts = function(_, opts)
      opts.options = opts.options or {}
      opts.options.theme = evoker_lualine_theme()
      opts.options.section_separators = { left = "", right = "" }
      opts.options.component_separators = { left = "│", right = "│" }
    end,
  },
}
