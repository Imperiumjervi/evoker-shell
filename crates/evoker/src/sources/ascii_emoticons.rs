//! Static 100 % pure-ASCII emoticon table and diacritic/case-insensitive incremental filter.

/// One pure-ASCII emoticon entry (`0x20..=0x7E` only, zero Unicode emojis).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsciiEmoticon {
    pub glyph: &'static str,
    pub label: &'static str,
    pub tags: &'static str,
}

/// Embedded static catalog of 32 pure-ASCII emoticons (~2 KB).
pub const ASCII_EMOTICONS: &[AsciiEmoticon] = &[
    AsciiEmoticon {
        glyph: "</3",
        label: "Corazon roto",
        tags: "broken heart sad dolor tristeza",
    },
    AsciiEmoticon {
        glyph: "<3",
        label: "Corazon",
        tags: "heart love amor querer",
    },
    AsciiEmoticon {
        glyph: ":)",
        label: "Sonrisa",
        tags: "smile happy feliz alegre",
    },
    AsciiEmoticon {
        glyph: ":(",
        label: "Triste",
        tags: "sad frown pena melancolia",
    },
    AsciiEmoticon {
        glyph: ":D",
        label: "Risa",
        tags: "grin laugh feliz alegria",
    },
    AsciiEmoticon {
        glyph: "XD",
        label: "Carcajada",
        tags: "lol laugh divertido risa",
    },
    AsciiEmoticon {
        glyph: "-_-",
        label: "Serio",
        tags: "deadpan meh cansado aburrido",
    },
    AsciiEmoticon {
        glyph: "T_T",
        label: "Llorando",
        tags: "cry crying llanto triste",
    },
    AsciiEmoticon {
        glyph: "^_^",
        label: "Contento",
        tags: "joy cute kawaii feliz",
    },
    AsciiEmoticon {
        glyph: ">_<",
        label: "Frustrado",
        tags: "argh cringe dolor esfuerzo",
    },
    AsciiEmoticon {
        glyph: "o_O",
        label: "Sorpresa",
        tags: "what confused sorprendido raro",
    },
    AsciiEmoticon {
        glyph: ":/",
        label: "Dudoso",
        tags: "unsure skeptical duda meh",
    },
    AsciiEmoticon {
        glyph: ":P",
        label: "Lengua",
        tags: "tongue playful broma",
    },
    AsciiEmoticon {
        glyph: "B)",
        label: "Genial",
        tags: "cool sunglasses gafas pro",
    },
    AsciiEmoticon {
        glyph: "\\o/",
        label: "Celebracion",
        tags: "cheer yay victoria festejo",
    },
    AsciiEmoticon {
        glyph: "=^.^=",
        label: "Gato",
        tags: "cat kitty michi felino",
    },
    AsciiEmoticon {
        glyph: ";)",
        label: "Guino",
        tags: "wink guino complice",
    },
    AsciiEmoticon {
        glyph: ":O",
        label: "Asombro",
        tags: "shock wow sorprendido boca",
    },
    AsciiEmoticon {
        glyph: ":|",
        label: "Neutral",
        tags: "straight pokerface serio",
    },
    AsciiEmoticon {
        glyph: ":'(",
        label: "Lagrima",
        tags: "tear crying triste pena",
    },
    AsciiEmoticon {
        glyph: ">:)",
        label: "Travieso",
        tags: "evil smirk picaro diablo",
    },
    AsciiEmoticon {
        glyph: "O:)",
        label: "Angel",
        tags: "innocent halo inocente bueno",
    },
    AsciiEmoticon {
        glyph: ":*",
        label: "Beso",
        tags: "kiss carino amor",
    },
    AsciiEmoticon {
        glyph: ":3",
        label: "Tierno",
        tags: "cute cat sonrisa dulce",
    },
    AsciiEmoticon {
        glyph: "._.",
        label: "Incomodo",
        tags: "awkward blank silencio",
    },
    AsciiEmoticon {
        glyph: "O_O",
        label: "Impactado",
        tags: "stare shocked alerta",
    },
    AsciiEmoticon {
        glyph: "-.-",
        label: "Agotado",
        tags: "tired sleepy sueno",
    },
    AsciiEmoticon {
        glyph: "^-^",
        label: "Amable",
        tags: "sweet smile feliz",
    },
    AsciiEmoticon {
        glyph: "\\m/",
        label: "Rock",
        tags: "metal music musica",
    },
    AsciiEmoticon {
        glyph: "<(^.^<)",
        label: "Baile",
        tags: "kirby dance fiesta",
    },
    AsciiEmoticon {
        glyph: "(o_o)/",
        label: "Saludo",
        tags: "wave hello hola",
    },
    AsciiEmoticon {
        glyph: "\\_(o_o)_/",
        label: "Encogerse",
        tags: "shrug idk nose duda",
    },
];

/// Normalizes text for case-insensitive and accent/diacritic-insensitive matching
/// (maps accented vowels and `ñ`/`Ñ` to base ASCII letters).
#[must_use]
pub fn normalize_search(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        for lower in ch.to_lowercase() {
            let mapped = match lower {
                'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
                'é' | 'è' | 'ë' | 'ê' => 'e',
                'í' | 'ì' | 'ï' | 'î' => 'i',
                'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
                'ú' | 'ù' | 'ü' | 'û' => 'u',
                'ñ' => 'n',
                'ç' => 'c',
                other => other,
            };
            out.push(mapped);
        }
    }
    out
}

/// Filters [`ASCII_EMOTICONS`] incrementally against `query` (case- and accent-insensitive)
/// across `glyph`, `label`, and `tags`, returning indices into [`ASCII_EMOTICONS`].
#[must_use]
pub fn filter_ascii_emoticons(query: &str) -> Vec<usize> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return (0..ASCII_EMOTICONS.len()).collect();
    }

    let needle = normalize_search(trimmed);
    let mut exact_or_prefix = Vec::new();
    let mut contains = Vec::new();

    for (idx, item) in ASCII_EMOTICONS.iter().enumerate() {
        let glyph_norm = normalize_search(item.glyph);
        let label_norm = normalize_search(item.label);
        let tags_norm = normalize_search(item.tags);

        if glyph_norm == needle || label_norm.starts_with(&needle) {
            exact_or_prefix.push(idx);
        } else if glyph_norm.contains(&needle)
            || label_norm.contains(&needle)
            || tags_norm.contains(&needle)
        {
            contains.push(idx);
        }
    }

    exact_or_prefix.extend(contains);
    exact_or_prefix
}

#[cfg(test)]
mod tests {
    use super::{ASCII_EMOTICONS, filter_ascii_emoticons, normalize_search};

    #[test]
    fn all_entries_are_strictly_printable_ascii_and_include_required_glyphs() {
        assert!(
            ASCII_EMOTICONS.len() >= 24,
            "expected at least 24 ASCII emoticons"
        );
        for item in ASCII_EMOTICONS {
            assert!(!item.glyph.is_empty());
            assert!(
                item.glyph.bytes().all(|b| (0x20..=0x7E).contains(&b)),
                "non-ASCII glyph: {}",
                item.glyph
            );
            assert!(
                item.label.is_ascii() && item.tags.is_ascii(),
                "non-ASCII metadata in {}",
                item.glyph
            );
        }

        let required = [
            "</3", "<3", ":)", ":(", ":D", "XD", "-_-", "T_T", "^_^", ">_<", "o_O", ":/", ":P",
            "B)", "\\o/", "=^.^=",
        ];
        for glyph in required {
            assert!(
                ASCII_EMOTICONS.iter().any(|e| e.glyph == glyph),
                "missing required ASCII emoticon `{glyph}`"
            );
        }
    }

    #[test]
    fn filter_matches_glyph_label_and_accented_spanish_queries() {
        assert_eq!(filter_ascii_emoticons("").len(), ASCII_EMOTICONS.len());

        let broken = filter_ascii_emoticons("</3");
        assert_eq!(
            broken.first().map(|&i| ASCII_EMOTICONS[i].glyph),
            Some("</3")
        );

        let heart = filter_ascii_emoticons("corazón");
        assert!(heart.iter().any(|&i| ASCII_EMOTICONS[i].glyph == "<3"));
        assert!(heart.iter().any(|&i| ASCII_EMOTICONS[i].glyph == "</3"));

        let wink = filter_ascii_emoticons("guiño");
        assert!(wink.iter().any(|&i| ASCII_EMOTICONS[i].glyph == ";)"));

        let none = filter_ascii_emoticons("zzz_no_existe_123");
        assert!(none.is_empty());

        assert_eq!(normalize_search("ÁÉÍÓÚÜÑ"), "aeiouun");
        assert_eq!(normalize_search("Pingüino ñandú"), "pinguino nandu");
    }
}
