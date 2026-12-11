# 덱 편집기 · 스마트홈 설계서 / Deck editor and smart home design

## 1. 목표 / Goals
- PC 커넥터에서 토스프론트 2호기 덱의 **스트림덱 · 스마트홈** 두 페이지 버튼을 편집한다.
- 버튼마다: 이미지(클립보드 붙여넣기 → 확대·이동으로 자르기), 마스킹(없음 · 둥근 네모 · 원), 이름(표시/숨김), 동작.
- 배열(열×행)과 버튼 위치를 바꾼다(끌어서 이동·교체).
- 스마트홈: Home Assistant 엔티티를 버튼에 연결하고 켜짐/꺼짐 상태를 보여준다.
- 편집기는 트레이 앱이 **풀 앱 창**(작업표시줄·창 테두리 있음)으로 연다. 닫으면 다시 트레이에만 남는다.

## 2. 어디에 저장하나 / Source of truth
| 데이터 | 위치 | 이유 |
|---|---|---|
| 덱 배치(`layout.json`), 버튼 이미지 | 2호기 수신기 `~/.config/tossfront-hub/deck/` | PC가 꺼져도 스마트홈 버튼은 동작해야 함 |
| HA 주소 · 토큰 | 2호기 `ha.json`, `ha-token`(0600) | HA 호출은 수신기가 직접. 토큰은 저장만 하고 PC로 돌려주지 않음 |
| 버튼이 여는 PC 프로그램 경로 | PC 커넥터 `config.json`의 실행 허용 목록(이름 = 버튼 id) | 덱은 프로그램 경로를 보낼 수 없다는 기존 보안 원칙 유지 |

HA 토큰은 **관리자가 아닌 HA 사용자**로 만든 장기 토큰을 권장한다(설정 변경 불가).

## 3. 데이터 모델 / Data model (`crates/proto/src/deck.rs`)
```jsonc
{
  "version": 1,
  "pages": [
    { "id": "deck", "name": "스트림덱", "columns": 4, "rows": 3, "keys": [ /* DeckKey */ ] },
    { "id": "home", "name": "스마트홈", "columns": 3, "rows": 3, "keys": [] }
  ]
}
// DeckKey
{
  "id": "k-1a2b3c4d",          // 버튼 고유 id. PC 실행 허용 목록 이름으로도 쓴다
  "slot": 5,                   // 0부터, 행 우선(row-major)
  "label": "터미널",
  "show_label": true,
  "image": "<sha256>",         // 마스킹까지 적용한 최종 PNG(덱이 그대로 그림)
  "source": "<sha256>",        // 마스킹 전 자른 원본 PNG(다시 편집할 때 사용)
  "mask": "rounded",           // none | rounded | circle
  "bg": "#FFFFFF",             // 이미지 없을 때 바탕
  "action": { "type": "pc", "action": { "kind": "run", "name": "k-1a2b3c4d" } }
}
```
- 배열: 열 2~6, 행 2~6. 배열을 줄여 칸 밖으로 나간 버튼은 저장 전에 빈 칸으로 옮기고, 자리가 없으면 저장을 막는다.
- 동작(`action.type`): `none` · `pc`(기존 `Action`: run/media_key/volume/set_volume/sleep/lock) · `ha`(`domain`, `service`, `entity_id`).
- 이미지: 288×288 PNG, 최대 400KB, 파일 이름은 SHA-256. 저장할 때 쓰이지 않는 이미지는 지운다.

## 4. 통신 / Protocol
커넥터 → 수신기 `Up::Request { id, req }`, 수신기 → 커넥터 `Down::Reply { id, reply }`.

| 요청(op) | 응답 |
|---|---|
| `get_deck` | `deck { layout, images: [sha…] }` |
| `put_image { sha, data(base64 png) }` | `ok` (sha·PNG 형식·크기 검사) |
| `put_deck { layout }` | `ok` (참조 이미지가 모두 있어야 함, 아니면 `error`) |
| `ha_status` | `ha_status { url, configured, ok, error }` |
| `ha_config { url, token? }` | `ha_status` (token 없으면 기존 유지) |
| `ha_entities` | `ha_entities { items: [{entity_id, name, domain, state}] }` |

## 5. 덱 화면 연동 / Deck UI
> 2호기 런처(docs/DEVICE-2.md)는 PC 편집기에서 저장한 배치를 사용한다. 버튼이 없는 페이지도 저장한 행·열 수대로 빈 칸을 표시한다.
> PC 편집기로 배치를 처음 저장하기 전에는 기존 기기 로컬 버튼(`deck.json`, 길게 눌러 편집)을 그대로 쓴다. 스마트홈 페이지는 수신기 배치만 쓴다.
> CPU/GPU/RAM 그래프 카드, 하단 볼륨·전원, 스와이프 등 2호기 화면 구성은 바꾸지 않는다.

- 수신기 로컬 소켓: `get_deck`, `press { page, key }`, `get_image { sha }` 요청, `deck_changed` · `ha_states { states }` 알림.
- `hub_ui.py`(127.0.0.1:47821): 기존 `GET /state` 응답에 `layout`(수신기 배치)과 `ha`(HA 상태)를 더한다. `GET /img/<sha>`, `POST /press`. 기존 `/deck`(로컬 버튼)은 그대로.
- `Main.qml`: 스와이프 두 페이지에 그리드를 그린다. 이미지가 있으면 이미지 그대로(마스킹은 이미 적용), 없으면 이름 타일. 스마트홈 타일은 켜짐이면 파란 바탕.
- 버튼 누름은 수신기가 처리: `pc` → 연결된 PC로 명령, `ha` → HA 서비스 호출 후 상태 즉시 갱신.
- HA 상태는 덱이 켜져 있을 때 3초마다 확인, 바뀐 것만 알린다.

## 6. 편집기 화면 / Editor window
- 크기 1180×780(최소 960×640), 테두리·작업표시줄 있음. 트레이 메뉴 "덱 편집", 상태 창 "덱 편집 ›" 줄에서 연다. 이미 열려 있으면 앞으로 가져온다.
- 왼쪽: 페이지 탭(스트림덱 · 스마트홈), 배열 선택(열×행), 실제 비율의 그리드 미리보기. 버튼을 끌어 다른 칸에 놓으면 이동, 다른 버튼 위면 서로 교체. 빈 칸을 누르면 새 버튼.
- 오른쪽: 선택한 버튼 설정.
  - 이미지: 붙여넣기 영역(Ctrl+V 또는 이미지 파일 끌어놓기) → 정사각 자르기(끌어서 이동, 슬라이더로 확대) → 마스킹(없음 · 둥근 네모 · 원) → 배경색.
  - 이름, 이름 표시.
  - 동작: PC 프로그램(경로 + 찾아보기 · 인자), 미디어, 볼륨, 절전, 잠금, 스마트홈(엔티티 선택 · 토글/켜기/끄기/실행).
  - 버튼 삭제.
- 위쪽: 연결 상태, "저장"(바뀐 게 있을 때만 활성). 저장 = 없는 이미지 업로드 → 배치 저장 → PC 실행 허용 목록 동기화.
- 스마트홈 탭 위쪽: HA 연결 줄(주소 · 토큰 · 연결 확인). 토큰은 입력만 가능, 저장된 값은 보여주지 않음.
- 토스 라이트 토큰(런처와 동일), 긴 설명 문구·펼침 메뉴 없음.

## 7. 실패 처리 / Failure handling
- PC 미연결이면 편집기는 "토스프론트와 연결되면 편집할 수 있어요" 한 줄과 상태만 보여준다.
- 저장 중 끊기면 아무것도 바뀌지 않는다(배치는 마지막 단계에서 한 번에 교체, 임시 파일 → rename).
- HA가 응답하지 않으면 스마트홈 타일은 흐리게, 누르면 실패 알림.

## 8. 범위 밖 / Not now
움직이는 GIF, 여러 PC 중 대상 선택, HA 웹소켓 실시간 구독, 페이지 3개 이상.

## 앱 프로필과 게임 FPS (v0.6)
- **덱 편집 → 프로세스 추가**: 실행 중인 프로세스 목록에서 `Wow.exe` 등을 검색해 선택한 뒤 버튼을 추가합니다. 목록에 없으면 프로그램을 실행하고 새로고침합니다. **앱 단축키**에는 게임에 지정된 키(예: `C`, `Ctrl+Shift+F1`) 한 조합을 입력합니다. 스마트홈과 기본 스트림덱은 별도입니다.
- 등록한 실행 파일이 Windows의 활성 창이면 앱 덱을 보여줍니다. 활성 앱을 벗어나면 기본 덱으로 돌아옵니다. PC는 저장된 로컬 단축키만 실행하며 키를 보내기 직전에도 활성 창을 확인합니다. 관리자 권한으로 실행한 게임은 일반 권한의 커넥터에서 키 입력이 제한될 수 있습니다.
- **FPS**: Intel [PresentMon 1.10.0 콘솔 실행 파일](https://github.com/GameTechDev/PresentMon/releases/tag/v1.10.0)을 준비해서 덱 편집기의 FPS에 전체 경로를 등록합니다. 등록 프로필이 활성일 때만 해당 PID의 프레임을 샘플링합니다. 첫 샘플을 받기 전, ETW 권한 부족, 지원하지 않는 캡처 또는 미설정 상태에서는 `—`로 표시합니다. 모니터 주사율이 아닌 게임 앱의 프레임 제출을 측정합니다.
- Windows 커넥터와 수신기를 같이 갱신하고, 2호기의 `Main.qml`과 `hub_ui.py`도 함께 교체해야 합니다. 수신기 바이너리 자동 업데이트만으로는 화면이 갱신되지 않습니다. 미니맵 스트리밍은 포함하지 않습니다.

### 카드 캡션 글꼴

기본은 Pretendard입니다. 본고딕(Noto Sans CJK KR), 본명조(Noto Serif CJK KR),
본고딕 고정폭(Noto Sans Mono CJK KR)은 설치된 글꼴을 사용합니다.
Windows에 같은 글꼴이 없으면 브라우저 미리보기는 기본 글꼴로 대체됩니다.
양쪽에서 같은 모양이 필요하면 동일한 CJK KR 글꼴을 설치하세요.
글꼴 파일을 릴리스에 포함하지 않습니다.

귀여운 캡션용으로 [주아](https://fonts.google.com/specimen/Jua),
[개구](https://fonts.google.com/specimen/Gaegu), [동글](https://fonts.google.com/specimen/Dongle)을
선택할 수 있습니다(SIL OFL). 같은 모양으로 보려면 Windows와 2호기 양쪽에
같은 글꼴을 설치하세요. 2호기의 사용자 글꼴 경로는 `~/.local/share/fonts/`입니다.
