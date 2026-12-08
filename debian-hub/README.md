# tossfront-hub

토스프론트(Debian)에서 도는 수신기. PC의 토스 커넥터 연결을 받고, 덱 화면에는 로컬 유닉스 소켓으로 전달한다.

## 실행 / Run
```sh
tossfront-hub serve                 # 기본 0.0.0.0:47820
tossfront-hub pair                  # 페어링 열기 → 코드 확인 → y
tossfront-hub watch                 # 지표·미디어·결과 알림 출력
tossfront-hub send '{"kind":"media_key","key":"play_pause"}'
tossfront-hub list | unpair <지문 앞부분> | info
```
설정·키: `~/.config/tossfront-hub/` (`hub.json`의 `name`, `listen` 변경 가능, 키 파일 권한 0600)

systemd 사용자 서비스: `tossfront-hub.service`를 `~/.config/systemd/user/`에 두고
`systemctl --user enable --now tossfront-hub`

## 덱 화면용 소켓 / Local socket
`$XDG_RUNTIME_DIR/tossfront-hub.sock` (권한 0600). 한 줄에 JSON 하나.

요청(`op`): `command{action,target?}`, `pair_open{seconds?}`, `pair_decide{accept}`, `pair_close`, `activity{active}`, `list`, `unpair{fingerprint}`, `info`

알림(`event`): `connected`, `disconnected`, `metrics`, `media`, `result`, `pair_code{name,code}`, `pair_done`, `pair_failed`

action 예: `{"kind":"media_key","key":"next"}`, `{"kind":"volume","step":"up"}`, `{"kind":"run","name":"터미널"}`, `{"kind":"sleep"}`, `{"kind":"lock"}`
