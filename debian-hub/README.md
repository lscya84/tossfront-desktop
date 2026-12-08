# tossfront-hub

토스프론트(Debian)에서 도는 수신기. PC의 토스 커넥터 연결을 받고, 덱 화면에는 로컬 유닉스 소켓으로 전달한다.

## 실행 / Run
```sh
tossfront-hub serve                 # 기본 0.0.0.0:47820
tossfront-hub pair                  # 페어링 열기 → 코드 확인 → y
tossfront-hub watch                 # 지표·미디어·결과 알림 출력
tossfront-hub send '{"kind":"media_key","key":"play_pause"}'
tossfront-hub send '{"kind":"set_volume","level":35}'   # 슬라이더용 0~100
tossfront-hub list | unpair <지문 앞부분> | info
tossfront-hub update                # GitHub 새 버전 설치
```

## 업데이트 / Updates
- `main`에 올라간 버전의 GitHub Release가 자동으로 만들어진다(`.github/workflows/release.yml`).
- 수신기는 6시간마다 확인해서 새 버전이 있으면 `update_available` 알림을 보낸다.
- `tossfront-hub update` 또는 소켓 `{"op":"update_apply"}`로 설치하면, SHA-256 확인 후 실행 파일을 바꾸고 그 자리에서 다시 시작한다.
- `hub.json`: `"auto_update": true`면 찾는 즉시 설치, `"update_check_hours": 0`이면 자동 확인 끔.
- 공개 저장소라 토큰은 필요 없다. 비공개로 바꾸면 읽기 전용 토큰(Contents: Read)을 `~/.config/tossfront-hub/github-token`에 두고 `chmod 600`.
설정·키: `~/.config/tossfront-hub/` (`hub.json`의 `name`, `listen` 변경 가능, 키 파일 권한 0600)

systemd 사용자 서비스: `tossfront-hub.service`를 `~/.config/systemd/user/`에 두고
`systemctl --user enable --now tossfront-hub`

## 덱 화면용 소켓 / Local socket
`$XDG_RUNTIME_DIR/tossfront-hub.sock` (권한 0600). 한 줄에 JSON 하나.

요청(`op`): `command{action,target?}`, `pair_open{seconds?}`, `pair_decide{accept}`, `pair_close`, `activity{active}`, `list`, `unpair{fingerprint}`, `info`, `update_check`, `update_apply`

알림(`event`): `connected`, `disconnected`, `metrics`, `media`, `volume{level,muted}`, `result`, `pair_code{name,code}`, `pair_done`, `pair_failed`, `update_available`, `updating`, `update_failed`

소켓에 새로 붙으면 연결된 PC와 마지막 곡·볼륨을 먼저 보내준다.

action 예: `{"kind":"media_key","key":"next"}`, `{"kind":"volume","step":"up"}`, `{"kind":"set_volume","level":35}`, `{"kind":"set_mute","muted":true}`, `{"kind":"run","name":"터미널"}`, `{"kind":"sleep"}`, `{"kind":"lock"}`
