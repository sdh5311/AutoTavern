//! 표 위치 4096 이상 카드의 번호를 counter(i32)에 담았다가 저장·로드한 뒤 다시 읽는다.
//! 스펙: hs_bg `docs/specs/stage3-unit1-carddb.md` "기존 숫자를 그대로 두는 배치"의 "숫자를 i32 등에
//! 담는 곳(예: counters 값에 idx+1)은 idx가 4096 이상이어도 잘리지 않는다", 결정 D-29 참고 2.
//!
//! 1b 표(4293장)에는 표 위치 4096 이상의 Tavern 주문이 있다. Magicfin Mycologist(하수인)와 그
//! 장신구(BG35_MagicItem_750)는 "Tavern 주문을 사면 1/1 Magicfin Apprentice를 얻고 그 주문을
//! 가르친다": 가르친 주문은 Apprentice의 counter에 들어간다. 저장(serde JSON)·로드 뒤
//! - Apprentice의 보이는 글("This casts 0.")이 그 주문 이름이고
//! - 내면 Battlecry로 그 주문을 시전한다(로그 "casts <이름>").
//!
//! 번호가 16비트로 잘리거나(표 위치 - 4096의 다른 카드) 표 위치와 저장 숫자를 섞으면(표 밖 번호)
//! 이름이 다르거나 panic한다.
//!
//! 등급: fast(외부 파일 없음).

mod common;
use common::*;

use taverngym::cards::CardKind;
use taverngym::debug::{DebugCmd, live_text, run_debug};
use taverngym::script::Shown;

const MYCOLOGIST: &str = "BG33_891";
const MAGICFIN_TRINKET: &str = "BG35_MagicItem_750";
const APPRENTICE: &str = "BG33_890t";

/// 표 위치 4096 이상의 Tavern 주문(표 순서).
fn wide_spells() -> Vec<CardId> {
    db().iter()
        .filter(|c| c.kind == CardKind::TavernSpell && c.tier > 0 && c.cid.idx() >= 4096)
        .map(|c| c.cid)
        .collect()
}

/// 검사할 주문 두 개: 4096 이상 중 첫 번째와 마지막(서로 다른 이름).
fn two_wide_spells() -> [CardId; 2] {
    let s = wide_spells();
    assert!(
        s.len() >= 2,
        "표 위치 4096 이상 Tavern 주문이 2장 이상 있어야 한다(1b 표): {}장, 표 {}장",
        s.len(),
        db().len()
    );
    let (a, b) = (s[0], *s.last().unwrap());
    assert_ne!(db().get(a).name, db().get(b).name);
    [a, b]
}

fn buy(g: &mut Game, spell: CardId) {
    run_debug(
        g,
        DebugCmd::AddSpell {
            p: 0,
            zone: "shop".into(),
            card: db().get(spell).id.clone(),
            data: 0,
        },
    )
    .unwrap();
    g.players[0].gold = 10;
    let slot = g.players[0].shop.len() - 1;
    g.apply(0, Action::Buy(slot)).unwrap();
}

fn save_and_load(g: &Game) -> Game {
    let json = serde_json::to_string(g).unwrap();
    let mut back: Game = serde_json::from_str(&json).unwrap();
    back.normalize_loaded()
        .expect("현재 표로 저장한 상태는 받는다");
    back
}

/// 손에 있는 Apprentice 하나의 자리.
fn the_apprentice(g: &Game) -> usize {
    let a = cid(APPRENTICE);
    let at: Vec<usize> = (0..g.players[0].hand.len())
        .filter(|i| g.players[0].hand[*i].item.card() == a)
        .collect();
    assert_eq!(at.len(), 1, "Apprentice 한 장");
    at[0]
}

fn hand_minion_text(g: &mut Game, idx: usize) -> Option<String> {
    let m = g.players[0].hand[idx].item.as_minion().unwrap().clone();
    g.with_recruit(0, |c| {
        let sh = Shown {
            side: 0,
            card: m.card,
            golden: m.golden,
            minion: Some(&m),
            data: 0,
        };
        live_text(c, &sh).map(|t| t.0)
    })
}

/// 저장·로드한 게임에서 Apprentice가 `spell`을 기억하고(보이는 글) 내면 시전한다(로그).
fn assert_taught_after_reload(g: &Game, spell: CardId, how: &str) {
    let name = db().get(spell).name.clone();
    let mut back = save_and_load(g);
    let at = the_apprentice(&back);
    let text = hand_minion_text(&mut back, at).unwrap_or_default();
    assert!(
        text.contains(&format!(" {name}.")),
        "{how}: 보이는 글 {text:?}에 {name}"
    );
    // 다른 하수인 없이 Apprentice만 낸다(대상 없는 주문은 대상을 묻지 않고 시전).
    back.players[0].board.clear();
    back.players[0].hand.swap(at, 0);
    back.players[0].hand.truncate(1);
    back.cfg.record_log = true;
    back.log.clear();
    back.apply(0, Action::Play { hand: 0, pos: 0 }).unwrap();
    while !back.players[0].pending.is_empty() {
        back.apply(0, Action::Choose(0)).unwrap();
    }
    let cast = back
        .log
        .iter()
        .filter(|l| l.contains(" casts "))
        .cloned()
        .collect::<Vec<_>>();
    assert!(
        cast.iter().any(|l| l.contains(&format!(" casts {name}"))),
        "{how}: 시전 로그 {cast:?}에 {name}"
    );
}

/// Magicfin Mycologist(murlocs_p1 Bought → counter) 경로.
#[test]
fn a_mycologist_teaches_a_spell_past_4096_that_survives_save_and_load() {
    for (k, spell) in two_wide_spells().into_iter().enumerate() {
        let mut g = game(4096 + k as u64);
        set_board(&mut g, 0, &[MYCOLOGIST]);
        g.players[0].hand.clear();
        buy(&mut g, spell);
        assert_taught_after_reload(&g, spell, &format!("Mycologist {spell:?}"));
    }
}

/// Magicfin 장신구(trinkets_p3 Bought → counter) 경로.
#[test]
fn the_magicfin_trinket_teaches_a_spell_past_4096_that_survives_save_and_load() {
    for (k, spell) in two_wide_spells().into_iter().enumerate() {
        let mut g = game(5096 + k as u64);
        g.players[0].trinkets = vec![cid(MAGICFIN_TRINKET)];
        g.players[0].hand.clear();
        buy(&mut g, spell);
        assert_taught_after_reload(&g, spell, &format!("trinket {spell:?}"));
    }
}
