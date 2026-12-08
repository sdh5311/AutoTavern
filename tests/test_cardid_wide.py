"""카드 번호 확장(단위 1a): TavernBench 실제 상태가 그대로 읽히고 진행된다.

스펙: hs_bg docs/specs/stage3-unit1-carddb.md "Scenario: 과거 표로 저장한 상태", 위험 R1·R4.
- N2-022: 0번 자리 장신구에 COPY 번호 0x8515(BG30_MagicItem_996의 두 번째 인스턴스)
- N2-023: 0번 자리 장신구에 COPY 번호 0x8a96(BG35_MagicItem_816t의 두 번째 인스턴스)
- D4-000: counters 키에 0x8000|idx(예: 0번 자리 0x8007)
기대 숫자와 카드 id는 1c2086a 빌드로 저장된 상태와 스펙에서 온다(구현에서 읽지 않는다).

등급: fast(상태 파일은 레포 안, 한 판 진행은 수 초 안).
"""

import gzip
import json
import sys
from functools import lru_cache
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tavernbench"))

from tavernbench import engine as E  # noqa: E402

STATES = ROOT / "tavernbench" / "data" / "eval" / "states.jsonl.gz"
PUBLISHED_LEN = 3983
PUBLISHED_FP = 10833040883741191591

# (상태, 자리, 표식 번호, 그 카드의 id)
MARKED_TRINKETS = [
    ("N2-022", 0, 0x8515, "BG30_MagicItem_996"),
    ("N2-023", 0, 0x8A96, "BG35_MagicItem_816t"),
]


@lru_cache(maxsize=1)
def _states() -> dict:
    with gzip.open(STATES, "rt", encoding="utf-8") as f:
        return {d["id"]: json.loads(d["state"]) for d in map(json.loads, f) if "state" in d}


def _load(sid: str):
    saved = _states()[sid]
    assert saved["card_table"] == PUBLISHED_FP and len(saved["pool"]["counts"]) == PUBLISHED_LEN
    return saved, E.from_state(json.dumps(saved))


@pytest.mark.parametrize("sid,seat,number,card", MARKED_TRINKETS)
def test_a_saved_copy_trinket_keeps_its_number_and_card(sid, seat, number, card):
    saved, g = _load(sid)
    assert number in saved["players"][seat]["trinkets"]
    # 다시 쓴 상태에서 모든 자리의 장신구 숫자가 그대로다.
    st = json.loads(g.state_json())
    assert [p["trinkets"] for p in st["players"]] == [p["trinkets"] for p in saved["players"]]
    # 엔진이 그 숫자를 같은 카드로 읽는다(표식 번호의 base 카드).
    shown = {t["cid"]: t["id"] for t in E.me(g, seat)["trinkets"]}
    assert shown[number] == card
    # 표식 없는 번호(표 위치)도 같은 카드이고, catalog의 그 위치가 그 카드다.
    base = number & 0x0FFF
    assert {c["cid"]: c["id"] for c in E.catalog().values()}[base] == card
    # 한 판 진행해도 오류가 없고, 장신구는 같은 숫자·같은 카드로 남는다.
    after = E.next_turn(g)
    assert after is not None and after.turn == g.turn + 1
    assert number in json.loads(after.state_json())["players"][seat]["trinkets"]
    assert {t["cid"]: t["id"] for t in E.me(after, seat)["trinkets"]}[number] == card


def test_saved_counter_keys_keep_their_numbers():
    saved, g = _load("D4-000")
    keys = [k for p in saved["players"] for k, _ in p["counters"]]
    assert 0x8007 in keys and any(k >= 0x8000 for k in keys)
    st = json.loads(g.state_json())
    assert [p["counters"] for p in st["players"]] == [p["counters"] for p in saved["players"]]
    # 몇 결정(한 판)을 진행해도 오류가 없고, 표식 키는 표식 키로 남는다(0x8000 비트가 남고
    # 표 밖 번호가 생기지 않는다).
    after = E.next_turn(g)
    assert after is not None and after.turn == g.turn + 1
    n_cards = len(E.catalog())
    for p in json.loads(after.state_json())["players"]:
        for k, _ in p["counters"]:
            base = (k & 0x0FFF) | ((k >> 16) << 12)
            assert base < n_cards, hex(k)
    keys_after = {k for k, _ in json.loads(after.state_json())["players"][0]["counters"]}
    assert 0x8007 in keys_after


def test_a_published_table_state_is_widened_after_the_table_grows():
    """1b(표가 3983장보다 길어짐) 뒤: 발행된 표의 상태가 앞부분 지문으로 받아지고 counts가
    현재 표 길이까지 0으로 늘며 card_table이 현재 지문이 된다. 그 전에는 건너뛴다."""
    n_cards = len(E.catalog())
    if n_cards <= PUBLISHED_LEN:
        pytest.skip(
            f"현재 표 {n_cards}장 <= 발행된 표 {PUBLISHED_LEN}장: 앞부분 지문 경로는 1b 뒤에 검사한다"
        )
    current_fp = json.loads(E._core.Game(1).state_json())["card_table"]
    assert current_fp != PUBLISHED_FP
    for sid in ("N2-022", "N2-023", "D4-000"):
        saved, g = _load(sid)
        st = json.loads(g.state_json())
        counts = st["pool"]["counts"]
        assert len(counts) == n_cards, sid
        assert counts[:PUBLISHED_LEN] == saved["pool"]["counts"], sid
        assert all(n == 0 for n in counts[PUBLISHED_LEN:]), sid
        assert st["card_table"] == current_fp, sid
        assert E.next_turn(g) is not None, sid
