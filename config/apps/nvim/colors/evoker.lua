-- Evoker Shell dynamic colorscheme for Neovim / lazy.nvim / LazyVim.
-- Reads $XDG_CACHE_HOME/evoker/palette.json live (supports dark, light, vivid, monochrome).

local M = {}

local DEFAULT_PALETTE = {
  bg = "#11161D",
  surface = "#171F29",
  chip_bg = "#0A0E14",
  border = "#2C3B4B",
  fg = "#E6EDF3",
  muted = "#7D93A8",
  accent1 = "#5FC3D9",
  accent2 = "#5CC9A7",
}

local function palette_path()
  local cache = vim.env.XDG_CACHE_HOME
  if cache and cache ~= "" then
    return cache .. "/evoker/palette.json"
  end
  return vim.fn.expand("~/.cache/evoker/palette.json")
end

local function load_palette()
  local ok_read, lines = pcall(vim.fn.readfile, palette_path())
  if not ok_read or not lines or #lines == 0 then
    return vim.deepcopy(DEFAULT_PALETTE)
  end
  local ok_json, decoded = pcall(vim.json.decode, table.concat(lines, "\n"))
  if not ok_json or type(decoded) ~= "table" then
    return vim.deepcopy(DEFAULT_PALETTE)
  end
  local pal = vim.deepcopy(DEFAULT_PALETTE)
  for k, v in pairs(decoded) do
    if type(v) == "string" and v:match("^#%x%x%x%x%x%x$") then
      pal[k] = v
    end
  end
  return pal
end

function M.palette()
  return load_palette()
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

function M.apply()
  local p = load_palette()
  local light = is_light_hex(p.bg)
  local transparent = vim.g.evoker_transparent == true
  local canvas_bg = transparent and "NONE" or p.bg

  local red = light and "#B42318" or "#E06C75"
  local yellow = light and "#9A6700" or "#E5C07B"
  local purple = light and "#7C3AED" or "#C678DD"
  local orange = light and "#B54708" or "#D19A66"
  local on_accent = is_light_hex(p.accent1) and "#11161D" or "#F4F7FA"

  vim.cmd("highlight clear")
  if vim.fn.exists("syntax_on") == 1 then
    vim.cmd("syntax reset")
  end
  vim.o.termguicolors = true
  vim.o.background = light and "light" or "dark"
  vim.g.colors_name = "evoker"

  local function hi(group, opts)
    vim.api.nvim_set_hl(0, group, opts)
  end

  -- Core UI
  hi("Normal", { fg = p.fg, bg = canvas_bg })
  hi("NormalNC", { fg = p.fg, bg = canvas_bg })
  hi("NormalFloat", { fg = p.fg, bg = p.surface })
  hi("FloatBorder", { fg = p.border, bg = p.surface })
  hi("FloatTitle", { fg = p.accent1, bg = p.surface, bold = true })
  hi("SignColumn", { fg = p.muted, bg = canvas_bg })
  hi("FoldColumn", { fg = p.muted, bg = canvas_bg })
  hi("EndOfBuffer", { fg = p.border, bg = canvas_bg })
  hi("VertSplit", { fg = p.border, bg = canvas_bg })
  hi("WinSeparator", { fg = p.border, bg = canvas_bg })

  -- Cursor, Lines & Selection
  hi("Cursor", { fg = on_accent, bg = p.accent1 })
  hi("CursorLine", { bg = p.surface })
  hi("CursorColumn", { bg = p.surface })
  hi("ColorColumn", { bg = p.surface })
  hi("LineNr", { fg = p.muted, bg = canvas_bg })
  hi("CursorLineNr", { fg = p.accent1, bg = p.surface, bold = true })
  hi("Visual", { fg = on_accent, bg = p.accent1 })
  hi("Search", { fg = on_accent, bg = p.accent2 })
  hi("IncSearch", { fg = on_accent, bg = p.accent1, bold = true })
  hi("MatchParen", { fg = p.accent1, bg = p.chip_bg, bold = true })

  -- Menus & Statusline
  hi("Pmenu", { fg = p.fg, bg = p.surface })
  hi("PmenuSel", { fg = on_accent, bg = p.accent1, bold = true })
  hi("PmenuSbar", { bg = p.chip_bg })
  hi("PmenuThumb", { bg = p.border })
  hi("StatusLine", { fg = p.fg, bg = p.surface })
  hi("StatusLineNC", { fg = p.muted, bg = p.chip_bg })
  hi("TabLine", { fg = p.muted, bg = p.chip_bg })
  hi("TabLineFill", { bg = p.chip_bg })
  hi("TabLineSel", { fg = on_accent, bg = p.accent1, bold = true })

  -- Syntax & Treesitter
  hi("Comment", { fg = p.muted, italic = true })
  hi("Constant", { fg = orange })
  hi("String", { fg = p.accent2 })
  hi("Character", { fg = p.accent2 })
  hi("Number", { fg = orange })
  hi("Boolean", { fg = orange })
  hi("Identifier", { fg = p.fg })
  hi("Function", { fg = p.accent1 })
  hi("Statement", { fg = purple })
  hi("Keyword", { fg = purple, bold = true })
  hi("Operator", { fg = p.accent1 })
  hi("Type", { fg = yellow })
  hi("Special", { fg = p.accent1 })
  hi("Delimiter", { fg = p.muted })
  hi("Title", { fg = p.accent1, bold = true })
  hi("Directory", { fg = p.accent1 })
  hi("Error", { fg = red, bold = true })
  hi("Todo", { fg = on_accent, bg = yellow, bold = true })

  hi("@comment", { link = "Comment" })
  hi("@string", { link = "String" })
  hi("@number", { link = "Number" })
  hi("@boolean", { link = "Boolean" })
  hi("@function", { link = "Function" })
  hi("@function.builtin", { fg = p.accent1, bold = true })
  hi("@keyword", { link = "Keyword" })
  hi("@type", { link = "Type" })
  hi("@variable", { fg = p.fg })
  hi("@variable.member", { fg = p.fg })
  hi("@property", { fg = p.accent2 })
  hi("@punctuation", { fg = p.muted })
  hi("@tag", { fg = p.accent1 })

  -- Diagnostics & Git
  hi("DiagnosticError", { fg = red })
  hi("DiagnosticWarn", { fg = yellow })
  hi("DiagnosticInfo", { fg = p.accent1 })
  hi("DiagnosticHint", { fg = p.accent2 })
  hi("DiagnosticUnderlineError", { undercurl = true, sp = red })
  hi("DiagnosticUnderlineWarn", { undercurl = true, sp = yellow })
  hi("DiffAdd", { fg = p.accent2, bg = p.surface })
  hi("DiffChange", { fg = yellow, bg = p.surface })
  hi("DiffDelete", { fg = red, bg = p.surface })
  hi("GitSignsAdd", { fg = p.accent2 })
  hi("GitSignsChange", { fg = yellow })
  hi("GitSignsDelete", { fg = red })

  -- Telescope / Snacks / Neo-tree / WhichKey
  hi("TelescopeNormal", { fg = p.fg, bg = p.surface })
  hi("TelescopeBorder", { fg = p.border, bg = p.surface })
  hi("TelescopePromptBorder", { fg = p.accent1, bg = p.surface })
  hi("TelescopeSelection", { fg = on_accent, bg = p.accent1, bold = true })
  hi("NeoTreeNormal", { fg = p.fg, bg = p.chip_bg })
  hi("NeoTreeNormalNC", { fg = p.fg, bg = p.chip_bg })
  hi("NeoTreeCursorLine", { bg = p.surface })
  hi("WhichKey", { fg = p.accent1, bold = true })
  hi("WhichKeyGroup", { fg = p.accent2 })
  hi("WhichKeyDesc", { fg = p.fg })
  hi("WhichKeyFloat", { bg = p.surface })
end

M.apply()
return M
