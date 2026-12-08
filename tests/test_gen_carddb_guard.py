"""R11: tools/gen_carddb.py는 hs_bg 변환기가 넓힌 표(meta에 `port`)를 덮어쓰지 않는다.

스펙: hs_bg docs/specs/stage3-unit1-carddb.md "Requirement: 엔진 쪽 데이터 반영과 정리(1b, AutoTavern)"
- 출력 파일 meta에 `port` 키가 있으면 쓰지 않고 이유를 내고 끝난다. `--check`도 같은 이유로 실패한다.

생성기는 원본 번들(content_pack) 없이 돌 수 없으므로, 모듈을 불러와 OUT을 tmp 파일로 바꾸고 번들 읽기(build)만
작은 가짜 표로 바꾼다. 나머지(render·finish·main의 쓰기·--check)는 실제 코드다.
대조군(port 없는 파일)은 같은 준비로 실제로 쓰이고 --check가 통과해야 한다: 거부가 번들 부재 같은 다른 이유가
아니라 `port` meta 때문임을 보인다.

등급: fast(외부 파일·네트워크 없음, 1초 안).
"""

import copy
import importlib.util
import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
GEN = ROOT / "tools" / "gen_carddb.py"
REAL_OUT = ROOT / "crates" / "taverngym" / "data" / "cards.json"

CARDS = [
    {"id": "TST_001", "dbf": 1, "kind": "minion", "name": "Test", "name_zh": "测试", "tier": 1,
     "atk": 1, "hp": 1, "text": "Taunt", "text_zh": "嘲讽"},
    {"id": "TST_002", "dbf": 2, "kind": "minion", "name": "Test 2", "name_zh": "测试二", "tier": 2,
     "atk": 2, "hp": 3, "text": "", "text_zh": ""},
]
META = {"client_version": "37.0.2.256589", "server_patch": "37.0.2", "count": 2}
PORT = {"from_build": "256589", "build": "258741", "scope": ["new_cards"], "length": 2,
        "fingerprint": 1}


@pytest.fixture
def gen(tmp_path, monkeypatch):
    """gen_carddb 모듈(새로 불러온 것). OUT은 tmp 파일, 번들은 빈 catalogue가 있는 tmp 폴더,
    overlay 없음, build()는 `gen.fake_db`를 돌려준다."""
    spec = importlib.util.spec_from_file_location("gen_carddb_under_test", GEN)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    bundle = tmp_path / "bundle"
    (bundle / "data").mkdir(parents=True)
    (bundle / "data" / "catalogue.jsonl").write_text("", encoding="utf-8")
    monkeypatch.setattr(mod, "OUT", tmp_path / "cards.json")
    monkeypatch.setattr(mod, "BUNDLE", bundle)
    monkeypatch.setattr(mod, "OVERLAY", tmp_path / "no_overlay.json")
    mod.fake_db = {"meta": dict(META), "cards": copy.deepcopy(CARDS)}
    monkeypatch.setattr(mod, "build", lambda: copy.deepcopy(mod.fake_db))
    return mod


def rendered(mod, meta):
    """생성기가 그 meta·카드로 쓸 텍스트(실제 render·finish)."""
    return mod.render(mod.finish({"meta": dict(meta), "cards": copy.deepcopy(CARDS)}))


def run_main(mod, monkeypatch, capsys, *args):
    """main()을 돌려 (종료 코드, 표준 출력+오류)를 낸다. 끝까지 가면 코드 0."""
    monkeypatch.setattr(sys, "argv", ["gen_carddb.py", *args])
    try:
        mod.main()
        code = 0
    except SystemExit as exc:
        code = exc.code
    out = capsys.readouterr()
    msg = out.out + out.err + (code if isinstance(code, str) else "")
    return code, msg


def failed(code):
    return code not in (0, None)


def test_control_a_table_without_port_is_written_and_checked(gen, monkeypatch, capsys):
    """대조군: port 없는 파일은 같은 준비로 실제로 덮어써지고, 같은 내용이면 --check가 0이다."""
    gen.OUT.write_bytes(b'{"meta":{"count":1},"cards":[\n{"id":"OLD"}\n]}\n')
    code, msg = run_main(gen, monkeypatch, capsys, "--bundle", str(gen.BUNDLE))
    assert code == 0, msg
    assert gen.OUT.read_text(encoding="utf-8") == rendered(gen, META)
    code, msg = run_main(gen, monkeypatch, capsys, "--check", "--bundle", str(gen.BUNDLE))
    assert code == 0, msg


def test_write_refuses_a_table_with_port_meta(gen, monkeypatch, capsys):
    """쓰기: OUT meta에 port가 있으면 0 아닌 코드, 이유에 port를 말하고, 파일 바이트는 그대로다.
    (생성기가 낼 내용은 파일과 달라서, 막지 않으면 파일이 바뀐다.)"""
    before = rendered(gen, dict(META, count=4293, port=PORT)).replace("TST_002", "TST_9").encode("utf-8")
    gen.OUT.write_bytes(before)
    code, msg = run_main(gen, monkeypatch, capsys, "--bundle", str(gen.BUNDLE))
    assert failed(code), msg
    assert "port" in msg, msg
    assert gen.OUT.read_bytes() == before


def test_check_refuses_a_table_with_port_meta_even_when_identical(gen, monkeypatch, capsys):
    """--check: 생성기 출력이 파일과 바이트까지 같아도(막지 않으면 'up to date'로 0) port meta가 있으면
    0 아닌 코드이고 이유에 port를 말한다. 파일은 그대로다."""
    meta = dict(META, port=PORT)
    gen.fake_db = {"meta": dict(meta), "cards": copy.deepcopy(CARDS)}
    text = rendered(gen, meta)
    gen.OUT.write_bytes(text.encode("utf-8"))
    code, msg = run_main(gen, monkeypatch, capsys, "--check", "--bundle", str(gen.BUNDLE))
    assert failed(code), msg
    assert "port" in msg, msg
    assert gen.OUT.read_bytes() == text.encode("utf-8")
    # 쓰기도 같은 파일에서 거부한다(내용이 같아 바이트로는 구별되지 않으므로 코드로 본다).
    code, msg = run_main(gen, monkeypatch, capsys, "--bundle", str(gen.BUNDLE))
    assert failed(code), msg


def meta_line(meta):
    """생성기 형식의 첫 줄(meta)."""
    return '{"meta":' + json.dumps(meta, ensure_ascii=False) + ',"cards":['


BROKEN_TABLES = {
    # 머지 충돌 표식: 첫 줄 meta는 온전하지만 파일 전체는 JSON이 아니다(리뷰 재현).
    "conflict": lambda first: (first + "\n<<<<<<< HEAD\n" + '{"id":"TST_001","dbf":1},\n=======\n'
                               + '{"id":"TST_009","dbf":9},\n>>>>>>> other\n]}\n'),
    # 일부만 쓰인 파일: meta 줄과 카드 한 줄 중간에서 끊김.
    "truncated": lambda first: first + '\n{"id":"TST_001","dbf":1,"kind":"min',
}


@pytest.mark.parametrize("broken", sorted(BROKEN_TABLES))
@pytest.mark.parametrize("mode", [[], ["--check"]])
def test_unparsable_table_with_meta_line_guard_is_refused(gen, monkeypatch, capsys, broken, mode):
    """D-32 지적 8: 파일 전체를 JSON으로 읽지 못해도(충돌 표식, 일부만 쓰인 파일) 첫 줄 meta에 `port`가 있으면
    쓰기·--check 모두 0 아닌 코드, 이유에 port를 말하고, 파일 바이트는 그대로다.
    막지 않으면 쓰기는 생성기 출력으로 덮어쓰고(바이트가 바뀜), --check는 'stale'로 실패한다(이유가 port가 아님)."""
    data = BROKEN_TABLES[broken](meta_line(dict(META, count=4293, port=PORT))).encode("utf-8")
    gen.OUT.write_bytes(data)
    code, msg = run_main(gen, monkeypatch, capsys, *mode, "--bundle", str(gen.BUNDLE))
    assert failed(code), msg
    assert "port" in msg and "stale" not in msg, msg
    assert gen.OUT.read_bytes() == data


@pytest.mark.parametrize("mode", [[], ["--check"]])
def test_conflict_marker_before_meta_lines_guard_is_refused(gen, monkeypatch, capsys, mode):
    """D-32 지적 8(PM 보완): 머지 충돌로 meta 줄이 밀려 첫 줄이 `<<<<<<< HEAD`이고, 다음에 port가 있는 meta,
    `=======`, port 없는 meta, `>>>>>>> x`가 오는 파일. 앞부분의 `{"meta":` 줄 중 하나라도 port가 있으면
    쓰기·--check 모두 0 아닌 코드, 이유에 port를 말하고, 파일 바이트는 그대로다(첫 줄만 보는 구현은 놓친다)."""
    lines = ["<<<<<<< HEAD", meta_line(dict(META, count=4293, port=PORT)), "=======",
             meta_line(dict(META, count=3983)), ">>>>>>> x", '{"id":"TST_001","dbf":1}', "]}", ""]
    data = "\n".join(lines).encode("utf-8")
    gen.OUT.write_bytes(data)
    code, msg = run_main(gen, monkeypatch, capsys, *mode, "--bundle", str(gen.BUNDLE))
    assert failed(code), msg
    assert "port" in msg and "stale" not in msg, msg
    assert gen.OUT.read_bytes() == data


@pytest.mark.parametrize("mode", [[], ["--check"]])
def test_reindented_committed_table_is_refused(gen, monkeypatch, capsys, mode):
    """D-32 지적 8(리뷰 재현): 실제 커밋된 cards.json(meta.port 있음)을 `json.dumps(indent=1)`로 다시 쓴 파일.
    `{"meta":`로 시작하는 줄이 없어(첫 줄은 `{`) meta 줄만 보는 구현은 놓친다. 파일 전체는 JSON으로 읽히므로
    meta.port를 보고 쓰기·--check 모두 0 아닌 코드, 이유에 port를 말하고, 파일 바이트는 그대로다."""
    table = json.loads(REAL_OUT.read_text(encoding="utf-8"))
    assert "port" in table["meta"], "커밋된 표 meta에 port가 없다"
    data = json.dumps(table, indent=1, ensure_ascii=False).encode("utf-8")
    assert not any(ln.startswith(b'{"meta":') for ln in data.split(b"\n"))
    gen.OUT.write_bytes(data)
    code, msg = run_main(gen, monkeypatch, capsys, *mode, "--bundle", str(gen.BUNDLE))
    assert failed(code), msg[-2000:]
    assert "port" in msg and "stale" not in msg, msg[-2000:]
    assert gen.OUT.read_bytes() == data


@pytest.mark.parametrize("mode", [[], ["--check"]])
def test_the_committed_table_is_guarded(mode, tmp_path):
    """실제 커밋된 cards.json(1b 반영본, meta.port 있음): 두 모드 모두 0 아닌 코드, 이유에 port, 바이트 그대로.
    번들은 빈 폴더라 막지 않아도 쓰지는 못하지만, 그때의 이유는 번들 없음이라 port를 말하지 않는다."""
    assert b'"port":' in REAL_OUT.read_bytes().split(b"\n", 1)[0], "커밋된 표 meta에 port가 없다"
    before = REAL_OUT.read_bytes()
    env = dict(os.environ, TAVERNGYM_BUNDLE=str(tmp_path), PYTHONIOENCODING="utf-8")
    p = subprocess.run([sys.executable, str(GEN), *mode], cwd=ROOT, env=env, capture_output=True,
                       timeout=60)
    msg = (p.stdout + p.stderr).decode("utf-8", "replace")
    assert p.returncode != 0, msg
    assert "port" in msg and "no resource bundle" not in msg, msg
    assert REAL_OUT.read_bytes() == before
