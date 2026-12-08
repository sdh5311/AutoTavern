//! 카드 번호 확장(단위 1a) 검사. 스펙: hs_bg `docs/specs/stage3-unit1-carddb.md`
//! "Requirement: 카드 번호 확장(1a)"와 위험 R1·R4.
//!
//! 기대값은 구현이 아니라 스펙의 배치에서 손으로 계산한다:
//! `n = (base & 0x0fff) | (mark << 12) | ((base >> 12) << 16)`,
//! `mark = (ordinal >> 1) | ((ordinal & 1) << 3)`.
//!
//! 등급: 모두 fast(외부 파일 없음, 실제 표는 `data/cards.json`을 컴파일 때 넣는다).

use std::collections::HashSet;
use std::sync::OnceLock;

use taverngym::cards::{CardDb, CardId, PUBLISHED_TABLES, db};
use taverngym::{Game, RulesConfig};

const REAL_CARDS: &str = include_str!("../data/cards.json");
/// 37.0.2 표(1c2086a): 길이와 앞부분 지문. 스펙의 "발행된 표" 값.
const PUBLISHED_LEN: usize = 3983;
const PUBLISHED_FP: u64 = 10833040883741191591;

/// 스펙의 4비트 인스턴스 표식.
fn mark(ordinal: u32) -> u32 {
    (ordinal >> 1) | ((ordinal & 1) << 3)
}

/// 스펙의 저장 숫자 배치.
fn spec_raw(base: u32, ordinal: u32) -> u32 {
    (base & 0x0fff) | (mark(ordinal) << 12) | ((base >> 12) << 16)
}

/// 카드 id를 표 순서대로, 각 id 뒤에 0 바이트를 붙여 FNV-1a(64비트)로 해시한다.
/// 이 계산이 맞는지는 `published_prefix_fingerprint_matches_the_spec`가 발행된 값으로 확인한다.
fn fnv_ids<'a>(ids: impl Iterator<Item = &'a str>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for id in ids {
        for b in id.bytes().chain(std::iter::once(0)) {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// 실제 cards.json의 모든 카드 줄(끝의 쉼표를 뺀 JSON 객체)과 머리.
fn all_real_lines() -> (&'static str, Vec<&'static str>) {
    let start = REAL_CARDS.find("\"cards\":[").expect("cards key") + "\"cards\":[".len();
    let head = &REAL_CARDS[..start];
    let cards: Vec<&str> = REAL_CARDS[start..]
        .lines()
        .map(|l| l.trim().trim_end_matches(','))
        .filter(|l| l.starts_with("{\"id\":"))
        .collect();
    (head, cards)
}

/// 실제 cards.json의 머리와 앞 3983장(발행된 표). 1b에서 표 뒤에 카드가 붙어도 같다.
fn real_parts() -> (&'static str, Vec<&'static str>) {
    let (head, mut cards) = all_real_lines();
    assert!(cards.len() >= PUBLISHED_LEN, "실제 표의 카드 줄 수");
    cards.truncate(PUBLISHED_LEN);
    (head, cards)
}

fn card_id_of(line: &str) -> &str {
    let rest = &line["{\"id\":\"".len()..];
    &rest[..rest.find('"').unwrap()]
}

fn assemble(head: &str, cards: &[String]) -> String {
    let mut s = String::with_capacity(cards.iter().map(|c| c.len() + 2).sum::<usize>() + 256);
    s.push_str(head);
    s.push('\n');
    s.push_str(&cards.join(",\n"));
    s.push_str("\n]}\n");
    s
}

static TEMPLATES: OnceLock<(&'static str, &'static str)> = OnceLock::new();

/// 실제 카드 줄 중 일반판(BG25_001)과 황금판(BG25_001_G)을 틀로 써서 새 카드 한 쌍을 만든다.
fn pair_lines(stem: &str, dbf: u32) -> [String; 2] {
    let (normal, golden) = *TEMPLATES.get_or_init(|| {
        let (_, cards) = real_parts();
        let find = |id: &str| -> &'static str {
            cards
                .iter()
                .find(|l| card_id_of(l) == id)
                .unwrap_or_else(|| panic!("{id} in table"))
        };
        (find("BG25_001"), find("BG25_001_G"))
    });
    let g = format!("{stem}_G");
    let n = normal
        .replacen("\"id\":\"BG25_001\"", &format!("\"id\":\"{stem}\""), 1)
        .replacen(
            "\"golden\":\"BG25_001_G\"",
            &format!("\"golden\":\"{g}\""),
            1,
        )
        .replacen("\"dbf\":95246", &format!("\"dbf\":{dbf}"), 1)
        .replacen("\"pools\":[\"minion\"]", "\"pools\":[]", 1);
    let gl = golden
        .replacen("\"id\":\"BG25_001_G\"", &format!("\"id\":\"{g}\""), 1)
        .replacen(
            "\"normal\":\"BG25_001\"",
            &format!("\"normal\":\"{stem}\""),
            1,
        )
        .replacen("\"dbf\":95248", &format!("\"dbf\":{}", dbf + 1), 1);
    assert!(
        n.contains(stem) && n.contains(&g) && gl.contains(&g),
        "틀 치환"
    );
    [n, gl]
}

/// 실제 표 뒤에 새 카드 쌍(일반판, 황금판)을 붙여 길이 `len`의 표를 만든다. 실제 표가 3983장
/// (홀수)이라 쌍의 일반판은 홀수 위치에 온다(4095 일반판, 4096 황금판). 한 장이 남으면 황금판
/// 없는 일반판 하나를 끝에 붙인다.
fn extended_table(len: usize) -> (String, Vec<String>) {
    let (head, real) = real_parts();
    assert!(len >= PUBLISHED_LEN);
    let mut cards: Vec<String> = Vec::with_capacity(len);
    cards.extend(real.iter().map(|s| s.to_string()));
    let mut k = 0u32;
    while cards.len() + 2 <= len {
        let [n, g] = pair_lines(&format!("ZZWIDE_{k}"), 9_000_000 + 2 * k);
        cards.push(n);
        cards.push(g);
        k += 1;
    }
    if cards.len() < len {
        cards.push(single_line("ZZSINGLE", 5_000_000));
    }
    (assemble(head, &cards), cards)
}

/// 황금판 없는 카드 한 장.
fn single_line(id: &str, dbf: u32) -> String {
    let [n, _] = pair_lines(id, dbf);
    n.replacen(&format!("\"golden\":\"{id}_G\""), "\"golden\":\"\"", 1)
}

// ---------------------------------------------------------------------------------------
// 시나리오: 기존 숫자를 그대로 두는 배치 (위험 R1)

const BASES: [usize; 5] = [0, 4095, 4096, 4097, 65535];

/// 대상 base 5개 x 표식 16개: base·idx·instance_ordinal이 보존되고, 저장 숫자가 스펙 배치와
/// 같고(base < 4096이면 지금 숫자 `base | mark << 12`), from_raw로 왕복한다.
#[test]
fn every_instance_of_every_base_round_trips_through_its_number() {
    let mut seen = HashSet::new();
    for &b in &BASES {
        let base = CardId::from_index(b);
        assert_eq!(base.idx(), b);
        assert_eq!(
            base.instance_ordinal(),
            0,
            "표 위치에서 만든 번호는 인스턴스 0"
        );
        assert_eq!(base.instance(0), base);
        for o in 0..16u16 {
            let c = base.instance(o);
            assert_eq!(c.base(), base, "base {b} ordinal {o}");
            assert_eq!(c.idx(), b, "base {b} ordinal {o}");
            assert_eq!(c.instance_ordinal(), o, "base {b} ordinal {o}");
            assert_eq!(
                c.raw(),
                spec_raw(b as u32, o as u32),
                "base {b} ordinal {o}"
            );
            if b < 4096 {
                // 과거 저장 상태의 숫자 그대로.
                assert_eq!(c.raw(), b as u32 | (mark(o as u32) << 12));
            }
            assert_eq!(CardId::from_raw(c.raw()), c, "base {b} ordinal {o}");
            assert!(seen.insert(c.raw()), "번호 겹침: base {b} ordinal {o}");
        }
    }
}

/// `copy()`는 인스턴스 1이다. 과거 상태의 COPY 숫자(TavernBench N2-022 `0x8515`, N2-023
/// `0x8a96`, D4-000 counters `0x8000|idx`)는 그대로이고, 4096 이상에서는 표식이 bits 12..16에
/// 남고 base 윗부분은 bits 16+로 간다.
#[test]
fn copy_is_instance_one_and_keeps_the_saved_numbers() {
    for &b in &BASES {
        let c = CardId::from_index(b);
        assert_eq!(c.copy(), c.instance(1), "base {b}");
        assert_eq!(c.copy().instance_ordinal(), 1);
        assert_eq!(c.copy().base(), c);
    }
    // 손으로 계산한 숫자.
    assert_eq!(CardId::from_index(0x515).copy().raw(), 0x8515);
    assert_eq!(CardId::from_index(0xa96).copy().raw(), 0x8a96);
    assert_eq!(CardId::from_index(7).copy().raw(), 0x8007);
    assert_eq!(CardId::from_raw(0x8515).idx(), 0x515);
    assert_eq!(CardId::from_raw(0x8515).instance_ordinal(), 1);
    assert_eq!(CardId::from_raw(0x8a96).base(), CardId::from_index(0xa96));
    assert_eq!(CardId::from_index(4096).raw(), 0x1_0000);
    assert_eq!(CardId::from_index(4096).copy().raw(), 0x1_8000);
    assert_eq!(CardId::from_index(4097).instance(2).raw(), 0x1_1001);
    assert_eq!(CardId::from_index(65535).instance(15).raw(), 0xf_ffff);
    assert_eq!(CardId::from_raw(0x1_8000).idx(), 4096);
    assert_eq!(CardId::from_raw(0x1_8000).instance_ordinal(), 1);
}

// ---------------------------------------------------------------------------------------
// 시나리오: 4096장을 넘는 표를 읽는다

/// 실제 표 뒤에 새 카드 쌍을 붙인 4401장 표. 4095·4096 자리가 한 쌍(일반판·황금판)이라
/// 경계를 넘는 golden/normal 연결도 본다.
#[test]
fn a_table_past_4096_cards_gives_every_card_its_own_number() {
    const LEN: usize = 4401;
    let (json, lines) = extended_table(LEN);
    let d = CardDb::from_json(&json);
    assert_eq!(d.len(), LEN);
    let mut seen = HashSet::new();
    for (i, line) in lines.iter().enumerate() {
        let id = card_id_of(line);
        let c = d.find(id).unwrap_or_else(|| panic!("{id} 찾기"));
        assert_eq!(c, CardId::from_index(i), "{id}");
        assert_eq!(c.idx(), i);
        assert_eq!(d.get(c).id, id);
        assert_eq!(d.get(c).cid, c);
        for o in 0..16u16 {
            let inst = c.instance(o);
            assert!(seen.insert(inst.raw()), "{id} 인스턴스 {o} 번호 겹침");
            assert_eq!(inst.base(), c);
            assert_eq!(inst.instance_ordinal(), o);
            assert_eq!(CardId::from_raw(inst.raw()), inst);
            // 표식은 카드 데이터를 바꾸지 않는다.
            assert_eq!(d.get(inst).id, id);
        }
    }
    assert!(d.try_get(CardId::from_index(LEN)).is_none());
    // 4096 경계를 넘는 쌍과 그 뒤의 쌍: 서로를 가리킨다.
    assert_eq!(card_id_of(&lines[4095]), "ZZWIDE_56");
    for (n, g) in [(4095usize, 4096usize), (4297, 4298), (LEN - 2, LEN - 1)] {
        let (n, g) = (CardId::from_index(n), CardId::from_index(g));
        assert_eq!(d.golden_of(n), g);
        assert_eq!(d.normal_of(g), n);
        assert_eq!(d.get(n).golden, Some(g));
        assert_eq!(d.get(g).normal, Some(n));
        assert!(d.get(g).is_golden() && !d.get(n).is_golden());
    }
    // 앞부분(실제 카드)은 전역 표와 같은 번호다.
    for id in [
        "BG25_001",
        "BG25_001_G",
        "BG30_MagicItem_996",
        "BG35_MagicItem_816t",
    ] {
        assert_eq!(d.find(id), db().find(id), "{id}");
    }
    assert_eq!(
        d.golden_of(d.find("BG25_001").unwrap()),
        d.find("BG25_001_G").unwrap()
    );
}

/// 상한 경계: 실제 카드 표 상한은 32767장이다(D-28, 선원 슬롯이 표 위치+1을 15비트에 담는다).
/// 32767장 표는 읽히고, 마지막 카드(base 32766)의 번호와 황금판 연결이 맞다. 번호 배치 자체는
/// 65536장까지 담는다(from_index·from_raw 수준).
#[test]
fn a_table_of_32767_cards_is_read() {
    const LEN: usize = 32767;
    let (json, lines) = extended_table(LEN);
    let d = CardDb::from_json(&json);
    assert_eq!(d.len(), LEN);
    let last = CardId::from_index(LEN - 1);
    assert_eq!(d.find(card_id_of(&lines[LEN - 1])), Some(last));
    // 3983 + 14392쌍: 마지막 카드는 마지막 쌍의 황금판.
    let n = CardId::from_index(LEN - 2);
    assert_eq!(d.golden_of(n), last);
    assert_eq!(d.normal_of(last), n);
    assert!(d.get(last).is_golden());
    // base 32766 = 0x7ffe: 아래 12비트 0xffe, 표식 15 -> 0xf000, 윗부분 7 << 16.
    assert_eq!(last.instance(15).raw(), 0x7_fffe | 0xf000);
    assert_eq!(CardId::from_raw(0x7_fffe | 0xf000), last.instance(15));
    assert_eq!(d.get(last.instance(15)).id, card_id_of(&lines[LEN - 1]));
    assert!(d.try_get(CardId::from_index(LEN)).is_none());
    // 번호 배치는 65536장까지: 표에 없어도 마지막 번호가 왕복한다.
    let top = CardId::from_index(65535).instance(15);
    assert_eq!(top.raw(), 0xf_ffff);
    assert_eq!(CardId::from_raw(0xf_ffff), top);
    assert_eq!(top.idx(), 65535);
}

// ---------------------------------------------------------------------------------------
// 시나리오: 과거 표로 저장한 상태 (앞부분 지문)

#[test]
fn published_prefix_fingerprint_matches_the_spec() {
    assert_eq!(PUBLISHED_TABLES, &[(PUBLISHED_LEN, PUBLISHED_FP)]);
    let (_, lines) = real_parts();
    // 이 파일의 FNV 계산이 스펙의 값과 맞는지(아래 단언들의 기준).
    assert_eq!(fnv_ids(lines.iter().map(|l| card_id_of(l))), PUBLISHED_FP);
    let d = CardDb::from_json(REAL_CARDS);
    assert_eq!(d.prefix_fingerprint(PUBLISHED_LEN), Some(PUBLISHED_FP));
    // 현재 지문은 표 전체의 지문이다(1a에서는 발행된 표 그대로라 같은 값).
    let (_, all) = all_real_lines();
    assert_eq!(d.len(), all.len());
    assert_eq!(d.fingerprint, fnv_ids(all.iter().map(|l| card_id_of(l))));
    assert_eq!(d.prefix_fingerprint(d.len()), Some(d.fingerprint));
    // 다른 길이의 앞부분.
    assert_eq!(
        d.prefix_fingerprint(100),
        Some(fnv_ids(lines[..100].iter().map(|l| card_id_of(l))))
    );
    assert_ne!(
        d.prefix_fingerprint(100),
        d.prefix_fingerprint(PUBLISHED_LEN)
    );
    // 표보다 긴 앞부분은 없다.
    assert_eq!(d.prefix_fingerprint(d.len() + 1), None);
}

/// 실제 표: 현재 지문이면 표 길이, 발행된 표의 지문이면 3983(1a에서는 둘이 같다), 그 밖은 None.
#[test]
fn the_current_table_accepts_its_own_fingerprint_only() {
    let d = CardDb::from_json(REAL_CARDS);
    assert_eq!(d.accepts_table(d.fingerprint), Some(d.len()));
    assert_eq!(d.accepts_table(PUBLISHED_FP), Some(PUBLISHED_LEN));
    assert_eq!(d.accepts_table(PUBLISHED_FP ^ 1), None);
    assert_eq!(d.accepts_table(0x0123_4567_89ab_cdef), None);
    // 전역 표도 같은 답을 낸다.
    assert_eq!(db().accepts_table(db().fingerprint), Some(db().len()));
}

/// 실제 표 뒤에 카드를 붙인 표: 발행된 표의 지문을 앞부분 길이로 받고, 자기 지문은 자기 길이로
/// 받는다. 다른 지문은 받지 않는다.
#[test]
fn a_longer_table_accepts_the_published_prefix() {
    let (json, lines) = extended_table(4100);
    let d = CardDb::from_json(&json);
    assert_ne!(d.fingerprint, PUBLISHED_FP);
    assert_eq!(d.fingerprint, fnv_ids(lines.iter().map(|l| card_id_of(l))));
    assert_eq!(d.prefix_fingerprint(PUBLISHED_LEN), Some(PUBLISHED_FP));
    assert_eq!(d.accepts_table(PUBLISHED_FP), Some(PUBLISHED_LEN));
    assert_eq!(d.accepts_table(d.fingerprint), Some(4100));
    assert_eq!(d.accepts_table(PUBLISHED_FP ^ 1), None);
    // 발행되지 않은 앞부분(길이 4000)의 지문: 앞부분이지만 목록에 없으므로 받지 않는다.
    let unpublished = d.prefix_fingerprint(4000).unwrap();
    assert_eq!(d.accepts_table(unpublished), None);
}

/// 앞부분의 카드 하나의 id가 바뀐 표는 발행된 표의 상태를 받지 않는다(카드 번호가 다른 카드를
/// 가리키게 된다). 발행된 길이보다 짧은 표도 받지 않는다.
#[test]
fn a_table_with_another_prefix_refuses_the_published_state() {
    let (head, real) = real_parts();
    for at in [0usize, 1301, PUBLISHED_LEN - 1] {
        let mut cards: Vec<String> = real.iter().map(|s| s.to_string()).collect();
        let old = card_id_of(real[at]).to_string();
        cards[at] = cards[at].replacen(
            &format!("\"id\":\"{old}\""),
            &format!("\"id\":\"{old}_X\""),
            1,
        );
        for k in 0..20 {
            cards.extend(pair_lines(&format!("ZZPREFIX_{k}"), 8_000_000 + 2 * k));
        }
        let d = CardDb::from_json(&assemble(head, &cards));
        assert_ne!(
            d.prefix_fingerprint(PUBLISHED_LEN),
            Some(PUBLISHED_FP),
            "{at}"
        );
        assert_eq!(d.accepts_table(PUBLISHED_FP), None, "{at}");
        assert_eq!(d.accepts_table(d.fingerprint), Some(PUBLISHED_LEN + 40));
    }
    // 짧은 표(발행된 표의 앞 3000장).
    let short: Vec<String> = real[..3000].iter().map(|s| s.to_string()).collect();
    let d = CardDb::from_json(&assemble(head, &short));
    assert_eq!(d.prefix_fingerprint(PUBLISHED_LEN), None);
    assert_eq!(d.accepts_table(PUBLISHED_FP), None);
    assert_eq!(d.accepts_table(d.fingerprint), Some(3000));
}

/// 상한 초과: 32768장 표는 읽을 때(게임 도중이 아니라) 실패한다. 배열 범위·정수 넘침 같은
/// 엉뚱한 panic이 아니라 표 크기나 상한(32767)을 밝히는 메시지다(D-28).
#[test]
fn a_table_past_the_limit_fails_with_a_clear_message() {
    const LEN: usize = 32768;
    let (_, mut lines) = extended_table(LEN - 1);
    lines.push(single_line("ZZOVER", 6_000_000));
    assert_eq!(lines.len(), LEN);
    let (head, _) = real_parts();
    let json = assemble(head, &lines);
    let err = std::panic::catch_unwind(|| CardDb::from_json(&json))
        .err()
        .expect("32768장 표는 실패한다");
    let msg = err
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default();
    assert!(
        msg.contains("32767") || msg.contains("32768"),
        "메시지: {msg}"
    );
    assert!(
        !msg.contains("index out of bounds") && !msg.contains("overflow"),
        "메시지: {msg}"
    );
}

// ---------------------------------------------------------------------------------------
// 시나리오: 앞부분 지문으로 받은 상태의 정규화 (위험 R4)

/// 발행된 표(3983장)로 저장한 상태를 더 긴 현재 표에서 불러오면 `pool.counts`가 현재 표 길이까지
/// 0으로 늘고 `card_table`이 현재 지문이 된다. 지금(1a) 표는 3983장이라 이 경로가 없으므로
/// 표 길이가 3983보다 길 때(1b 뒤)만 단언한다.
#[test]
fn a_state_from_the_published_table_is_widened_on_load() {
    let d = db();
    if d.len() <= PUBLISHED_LEN {
        eprintln!(
            "건너뜀: 현재 표 {}장 <= 발행된 표 {PUBLISHED_LEN}장. 앞부분 지문 경로는 표가 길어진 뒤(1b)에 검사한다.",
            d.len()
        );
        return;
    }
    let mut g = Game::new(9601, RulesConfig::default());
    let before = g.pool.counts.clone();
    assert_eq!(before.len(), d.len());
    // 발행된 표로 저장한 상태처럼 만든다.
    g.pool.counts.truncate(PUBLISHED_LEN);
    g.card_table = PUBLISHED_FP;
    let json = serde_json::to_string(&g).unwrap();
    let mut back: Game = serde_json::from_str(&json).unwrap();
    back.normalize_loaded().expect("발행된 표의 상태는 받는다");
    assert_eq!(back.pool.counts.len(), d.len());
    assert_eq!(back.pool.counts[..PUBLISHED_LEN], before[..PUBLISHED_LEN]);
    assert!(back.pool.counts[PUBLISHED_LEN..].iter().all(|n| *n == 0));
    assert_eq!(back.card_table, d.fingerprint);
    // 다시 저장하면 현재 지문으로 저장된다.
    let again: Game = serde_json::from_str(&serde_json::to_string(&back).unwrap()).unwrap();
    assert_eq!(again.card_table, d.fingerprint);
    assert!(again.check_loaded().is_ok());
    // 앞부분 지문이 아닌 상태는 여전히 거부한다.
    let mut other: Game = serde_json::from_str(&json).unwrap();
    other.card_table = PUBLISHED_FP ^ 1;
    assert!(other.normalize_loaded().is_err());
}

/// 지금 표의 상태(지문이 현재 표와 같음)는 바꾸지 않고 받는다. 다른 지문의 상태와 counts 길이가
/// 다른 상태는 거부한다. 1a에서도 돈다.
#[test]
fn normalizing_a_current_state_changes_nothing_and_refuses_others() {
    let d = db();
    let g = Game::new(9602, RulesConfig::default());
    let json = serde_json::to_string(&g).unwrap();
    let mut same: Game = serde_json::from_str(&json).unwrap();
    same.normalize_loaded().expect("현재 표의 상태");
    assert_eq!(same.pool.counts, g.pool.counts);
    assert_eq!(same.card_table, d.fingerprint);
    let mut other: Game = serde_json::from_str(&json).unwrap();
    other.card_table ^= 1;
    assert!(other.normalize_loaded().is_err());
    // 현재 지문인데 counts가 짧은 상태: 늘리지 않고 거부한다(앞부분 지문 경로가 아니다).
    let mut short: Game = serde_json::from_str(&json).unwrap();
    short.pool.counts.truncate(3000);
    assert!(short.normalize_loaded().is_err());
    assert_eq!(short.pool.counts.len(), 3000);
}
