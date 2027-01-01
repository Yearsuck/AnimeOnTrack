//! Which AniList novel an entry with a translated title is. The Spanish sites give no original
//! title, and AniList rarely lists the Spanish one, so nothing in the two names can match.
//! Each row was checked by hand against both pages. A novel that is not here is still found when
//! its title matches, and can be picked by hand otherwise.

/// (AniList id, slug on the site, original title: a search by hand finds the entry by it too).
type Row = (i64, &'static str, &'static str);

const SAITOU: &[Row] = &[
    (130687, "alya-quien-se-sienta-al-lado-suele-susurrar-cosas-en-ruso", "Tokidoki Bosotto Russiago de Dereru Tonari no Alya-san"),
    (209617, "alya-la-valiente-heroina-que-a-veces-susurra-cosas-en-ruso", "Tokidoki Bosotto Russiago de Dereru Yuusha no Alya-san"),
    (210803, "agencia-yaebuki", "Yaebuki Kikan"),
    (189424, "amamori-junna-es-humeda", "Amamori Junna wa Shitsudo ga Takai"),
    (182415, "despues-de-que-mi-amiga-de-la-infancia-me-tratara-a-mis-espa", "Osananajimi ni Kage de Tsugou no Yoi Otoko Yobawari Sareta Ore wa"),
    (193739, "detective-inmortal-reidou-momiji", "Fushi Tantei Reidou Momiji"),
    (146870, "el-aprendiz-expulsado-del-grupo-del-heroe-que-se-vuelve-todo", "Yuusha Party wo Oidasareta Kiyou Binbou"),
    (219496, "el-heroe-vengador", "Tsuihousaki ga Rekidai Yuusha no Hakaba Datta node"),
    (122680, "el-mago-de-hielo-que-dominara-el-mundo", "Hyouken no Majutsushi ga Sekai wo Suberu"),
    (144223, "el-mantenido-de-la-princesa-caballero", "Himekishi-sama no Himo"),
    (135276, "hay-demasiadas-heroinas-perdedoras", "Make Heroine ga Oosugiru! Makeine"),
    (128801, "heroina-santa-no-soy-una-sirvienta-todoterreno-con-orgullo", "Heroine? Seijo? Iie, All Works Maid desu"),
    (217358, "kageyama-kun-dirige-la-juventud-desde-las-sombras", "Kageyama-kun no Anyaku x Seishun Direction"),
    (144071, "la-heroina-del-otome-lucha-por-sobrevivir", "Otome Game no Heroine de Saikyou Survival"),
    (146402, "las-cronicas-de-guerra-de-romelia", "Romelia Senki"),
    (195519, "las-notas-cientificas-de-delta-y-gamma", "Delta to Gamma no Rigakubu Note"),
    (136833, "los-secretos-de-la-bruja-del-silencio", "Silent Witch: Chinmoku no Majo no Kakushigoto"),
    (185638, "los-secretos-de-la-bruja-del-silencio-another-el-ascenso-del", "Silent Witch -another-"),
    (180581, "mi-amiga-de-la-infancia-parece-ser-la-heroina-principal", "Ore no Osananajimi wa Main Heroine Rashii"),
    (154010, "nia-liston-la-doncella-despiadada", "Kyouran Reijou Nia Liston"),
    (188598, "oshi-no-ko-estudio-para-dos", "Oshi no Ko: Futari no Etude"),
    (116799, "podria-pedirle-una-ultima-cosa", "Saigo ni Hitotsu dake Onegai Shite mo Yoroshii Deshou ka"),
    (177184, "porque-no-tomar-a-ambas-gemelas-como-tus-novias", "Futago Matomete Kanojo ni Shinai?"),
    (115935, "spy-classroom", "Spy Kyoushitsu"),
    (214025, "straylight-run", "Straylight Run"),
    (220587, "una-chica-hermosa-me-confeso-su-amor-como-un-juego-de-castigo-pero-des", "Batsu Game de Kokuhaku Shite Kita Bishoujo"),
    (126268, "viviendo-con-mi-hermanastra", "Gimai Seikatsu"),
];

const DEVILNOVELS: &[Row] = &[
    (85737, "re-empezando-una-vida-en-un-mundo-diferente", "Re:Zero kara Hajimeru Isekai Seikatsu"),
    (86355, "mi-vida-reencarnado-como-slime", "Tensei Shitara Slime Datta Ken"),
    (99003, "the-death-mage", "Yondome wa Iyana Shi Zokusei Majutsushi"),
    (101770, "nozomanu-fushi-no-boukensha", "The Unwanted Undead Adventurer"),
    (101829, "a-wild-last-boss-appeared", "Yasei no Last Boss ga Arawareta!"),
    (142688, "mago-del-agua", "Mizu Zokusei no Mahoutsukai"),
];

fn rows(source: &str) -> &'static [Row] {
    match source {
        "saitou" => SAITOU,
        "devilnovels" => DEVILNOVELS,
        _ => &[],
    }
}

/// The entry of `source` for an AniList novel.
pub fn slug_of(source: &str, anilist_id: i64) -> Option<&'static str> {
    rows(source).iter().find(|r| r.0 == anilist_id).map(|r| r.1)
}

/// The AniList novel an entry of `source` is known to be.
pub fn anilist_id_of(source: &str, slug: &str) -> Option<i64> {
    rows(source).iter().find(|r| r.1 == slug).map(|r| r.0)
}

/// The original title of an entry of `source`.
pub fn original_of(source: &str, slug: &str) -> Option<&'static str> {
    rows(source).iter().find(|r| r.1 == slug).map(|r| r.2)
}

/// Every slug listed for `source`.
#[cfg(test)]
pub fn slugs(source: &str) -> impl Iterator<Item = &'static str> {
    rows(source).iter().map(|r| r.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_novel_and_each_entry_appears_once_and_the_slugs_are_valid() {
        for source in ["saitou", "devilnovels"] {
            let list = rows(source);
            assert!(!list.is_empty());
            for (i, (id, slug, _)) in list.iter().enumerate() {
                assert!(crate::novel::catalogue::slug_ok(slug), "{slug}");
                assert!(!list[..i].iter().any(|r| r.0 == *id || r.1 == *slug), "{slug} twice");
            }
        }
    }
}
