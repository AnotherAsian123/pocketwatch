//! The groups and members to watch, and how sellers write their names.

pub struct Member {
    pub name: &'static str,
    pub top: bool,
    /// Japanese, Korean and lower-case English spellings.
    pub spellings: &'static [&'static str],
}

pub struct Group {
    pub name: &'static str,
    pub japanese_search: &'static str,
    pub korean_search: &'static str,
    pub spellings: &'static [&'static str],
    pub members: &'static [Member],
}

const fn top(name: &'static str, spellings: &'static [&'static str]) -> Member {
    Member { name, top: true, spellings }
}

const fn other(name: &'static str, spellings: &'static [&'static str]) -> Member {
    Member { name, top: false, spellings }
}

pub const GROUPS: &[Group] = &[
    Group {
        name: "TWICE",
        japanese_search: "TWICE",
        korean_search: "트와이스",
        spellings: &["twice", "トゥワイス", "트와이스"],
        members: &[
            top("Jihyo", &["ジヒョ", "지효", "jihyo"]),
            other("Nayeon", &["ナヨン", "나연", "nayeon"]),
            other("Jeongyeon", &["ジョンヨン", "정연", "jeongyeon"]),
            other("Momo", &["モモ", "모모", "momo"]),
            other("Sana", &["サナ", "사나", "sana"]),
            other("Mina", &["ミナ", "미나", "mina"]),
            other("Dahyun", &["ダヒョン", "다현", "dahyun"]),
            other("Chaeyoung", &["チェヨン", "채영", "chaeyoung"]),
            other("Tzuyu", &["ツウィ", "쯔위", "tzuyu"]),
        ],
    },
    Group {
        name: "Red Velvet",
        japanese_search: "Red Velvet",
        korean_search: "레드벨벳",
        spellings: &["red velvet", "redvelvet", "レッドベルベット", "レドベル", "레드벨벳", "레벨"],
        members: &[
            top("Joy", &["ジョイ", "조이", "joy"]),
            other("Irene", &["アイリーン", "아이린", "irene"]),
            other("Seulgi", &["スルギ", "슬기", "seulgi"]),
            other("Wendy", &["ウェンディ", "웬디", "wendy"]),
            other("Yeri", &["イェリ", "예리", "yeri"]),
        ],
    },
    Group {
        name: "Oh My Girl",
        japanese_search: "OH MY GIRL",
        korean_search: "오마이걸",
        spellings: &["oh my girl", "ohmygirl", "オーマイガール", "オマゴル", "오마이걸"],
        members: &[
            top("Hyojung", &["ヒョジョン", "효정", "hyojung"]),
            other("Mimi", &["ミミ", "미미", "mimi"]),
            other("YooA", &["ユア", "유아", "yooa"]),
            other("Seunghee", &["スンヒ", "승희", "seunghee"]),
            other("Yubin", &["ユビン", "유빈", "yubin", "ビニ", "비니", "binnie"]),
            other("Arin", &["アリン", "아린", "arin"]),
            other("Jiho", &["ジホ", "지호", "jiho"]),
        ],
    },
    Group {
        name: "WJSN",
        japanese_search: "宇宙少女",
        korean_search: "우주소녀",
        spellings: &["wjsn", "宇宙少女", "우주소녀", "cosmic girls"],
        members: &[
            top("Seola", &["ソラ", "설아", "seola"]),
            other("Bona", &["ボナ", "보나", "bona"]),
            other("Exy", &["エクシ", "엑시", "exy"]),
            other("Soobin", &["スビン", "수빈", "soobin"]),
            other("Luda", &["ルダ", "루다", "luda"]),
            other("Dawon", &["ダウォン", "다원", "dawon"]),
            other("Eunseo", &["ウンソ", "은서", "eunseo"]),
            other("Yeoreum", &["ヨルム", "여름", "yeoreum"]),
            other("Dayoung", &["ダヨン", "다영", "dayoung"]),
            other("Yeonjung", &["ヨンジョン", "연정", "yeonjung"]),
        ],
    },
    Group {
        name: "STAYC",
        japanese_search: "STAYC",
        korean_search: "스테이씨",
        spellings: &["stayc", "ステイシー", "스테이씨"],
        members: &[
            top("Sieun", &["シウン", "시은", "sieun"]),
            other("Sumin", &["スミン", "수민", "sumin"]),
            other("Isa", &["アイサ", "아이사", "isa"]),
            other("Seeun", &["セウン", "세은", "seeun"]),
            other("Yoon", &["ユン", "윤", "yoon"]),
            other("J", &["ジェイ", "재이"]),
        ],
    },
];

/// Longer names that contain a watched spelling but belong to someone or something else.
const LOOKALIKES: &[&str] = &["ジヒョン", "지효진", "조이현", "조이풀", "연시은", "エンジョイ"];

/// Lower-cases and blanks out lookalike names, ready for `mentions`.
pub fn normalise(text: &str) -> String {
    let mut t = text.to_lowercase();
    for l in LOOKALIKES {
        t = t.replace(l, " ");
    }
    t
}

/// Whether `text` has `word`. Latin words must stand alone, so "sana" is not found in "sanae".
pub fn mentions(text: &str, word: &str) -> bool {
    let latin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphabetic());
    text.match_indices(word).any(|(at, _)| {
        !word.is_ascii() || (!latin(text[..at].chars().next_back()) && !latin(text[at + word.len()..].chars().next()))
    })
}

fn any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| mentions(text, w))
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Who {
    pub group: Option<&'static str>,
    pub members: Vec<&'static str>,
    pub top: bool,
}

/// Works out the group and members. The title is trusted first, because descriptions often list
/// every member as tags.
pub fn identify(title: &str, description: &str) -> Who {
    let (title, description) = (normalise(title), normalise(description));
    let group = GROUPS
        .iter()
        .find(|g| any(&title, g.spellings))
        .or_else(|| GROUPS.iter().find(|g| any(&description, g.spellings)));
    let Some(group) = group else { return Who::default() };
    let within = |text: &str| -> Vec<&'static Member> { group.members.iter().filter(|m| any(text, m.spellings)).collect() };
    let mut members = within(&title);
    if members.is_empty() {
        members = within(&description);
        if members.len() > 2 {
            members.clear();
        }
    }
    Who { group: Some(group.name), top: members.iter().any(|m| m.top), members: members.iter().map(|m| m.name).collect() }
}

/// Whether a title names any watched group or member; cheap check before reading the description.
pub fn could_match(title: &str) -> bool {
    let t = normalise(title);
    GROUPS.iter().any(|g| any(&t, g.spellings) || g.members.iter().any(|m| any(&t, m.spellings)))
}

/// How to write the watched members named in `text`, such as "ジヒョ = Jihyo".
pub fn glossary(text: &str) -> Vec<String> {
    let t = normalise(text);
    let groups = GROUPS.iter().filter(|g| any(&t, g.spellings));
    groups
        .flat_map(|g| g.members)
        .flat_map(|m| m.spellings.iter().filter(|s| !s.is_ascii() && mentions(&t, s)).map(|s| format!("{s} = {}", m.name)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_group_and_member() {
        let w = identify("TWICE ジヒョ 直筆サイン入り チェキ", "");
        assert_eq!((w.group, w.members, w.top), (Some("TWICE"), vec!["Jihyo"], true));
        let w = identify("스테이씨 아이사 싸인 폴라", "#시은 #세은 #윤 #재이");
        assert_eq!((w.members, w.top), (vec!["Isa"], false));
    }

    #[test]
    fn ignores_lookalikes() {
        assert_eq!(identify("パク・ジヒョン俳優 サイン入りチェキ", "").group, None);
        assert!(identify("레드벨벳 싸인 폴라", "조이현").members.is_empty());
        assert!(!mentions("sanae", "sana"));
    }

    #[test]
    fn lists_names_for_the_translator() {
        assert_eq!(glossary("TWICE ジヒョ チェキ"), ["ジヒョ = Jihyo"]);
    }

    #[test]
    fn a_tag_list_does_not_name_a_member() {
        assert!(identify("TWICE サイン入りチェキ", "ナヨン モモ サナ ジヒョ").members.is_empty());
    }
}
