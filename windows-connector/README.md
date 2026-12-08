# 토스 커넥터 (Windows 트레이) / Toss Connector

PC 정보와 명령을 토스프론트로 주고받는 트레이 앱. 콘솔 창 없이 트레이에서만 동작한다.
원본 toss-connector 코드를 복사하지 않은 독립 구현이며, 기존 커넥터·페어링과는 따로 돈다.

## 구성 / Layout
| 경로 | 내용 |
|---|---|
| `../crates/proto` | 공통 메시지, TLS 1.3, 지문 고정, 6자리 확인 코드 |
| `agent` | 연결 유지(최대 30초 백오프), 지표, 미디어, 명령 실행 |
| `cli` | 개발·점검용 `toss-connector-cli` |
| `tray` | Tauri 2 트레이 앱 `toss-connector.exe`, MSI |
| `../debian-hub` | 토스프론트 쪽 수신기 `tossfront-hub` |

## 보안 / Security
- 양쪽 모두 자체 서명 인증서(ECDSA P-256), TLS 1.3만 허용.
- 페어링: 토스프론트에서 페어링을 열고(최대 10분) PC에서 주소 입력 → 양쪽 화면에 같은 6자리 코드 → 둘 다 승인해야 저장. 중간자가 끼면 코드가 달라진다.
- 이후 연결은 서로 저장한 지문이 맞아야만 성립. 페어링 안 된 PC는 수신기가 거부한다.
- PC 개인키는 Windows 자격 증명 관리자(DPAPI)에 보관. 평문 파일 없음.
- 토스프론트는 프로그램 경로를 보낼 수 없다. PC 설정의 "실행 허용 프로그램" 이름만 실행된다.

## 지표 / Metrics
- CPU·RAM: Windows 기본 카운터. GPU 사용률·온도·VRAM: NVIDIA NVML(드라이버 포함).
- CPU 온도: HWiNFO의 Shared Memory Support가 켜져 있을 때만. 커널 드라이버(WinRing0/PawnIO)는 넣지 않는다.
- 토스프론트 화면이 꺼지면(`activity` false) 수집을 멈추고 NVML도 해제한다.
- AMD GPU 값은 아직 없음(`—`).
- 볼륨: 기본 출력 장치 볼륨(0~100)·음소거를 0.3초마다 확인해 바뀔 때만 보낸다. `set_volume`, `set_mute`로 바로 지정 가능(슬라이더용).

## 파일 / Files
- 설정: `%APPDATA%\TossConnector\config.json`
- 로그: `%LOCALAPPDATA%\TossConnector\logs` (하루 단위, 최대 5개)
- 자동 시작: 설정 화면 토글(로그인 시, 관리자 권한 불필요)

## 종료 / Shutdown
- 토스프론트 전원 메뉴: 지금 종료, 15·30·60분 뒤 종료 예약, 예약 취소. Windows 기본 `shutdown.exe`를 쓰며 관리자 권한이 필요 없다.
- 예약하면 Windows 알림이 뜨고, 커넥터가 예약 시각을 토스프론트로 보내 남은 시간을 보여준다. PC에서 직접 `shutdown /a`로 취소한 경우는 알 수 없다.

## 업데이트 / Updates
- 시작 30초 뒤와 6시간마다 GitHub 최신 릴리스를 확인하고, 새 버전이면 알림 한 번 + 상태 창에 "새 버전 · 업데이트" 줄, 트레이 메뉴 "업데이트 설치".
- 누르면 `toss-connector-x64.msi`를 받아 `.sha256`과 맞을 때만 설치(진행 막대만, 관리자 승인 창 1회) 후 앱을 다시 켠다.
- 설치는 승인 창이 뜨므로 자동으로 하지 않는다. 설정 화면 아래 버전을 누르면 바로 확인.

## 빌드 / Build
GitHub Actions `ci`가 Windows에서 MSI·포터블 exe를 만들어 아티팩트로 올린다.
로컬: `cd windows-connector/tray && npx @tauri-apps/cli@2 build`

서명하지 않은 exe·MSI라 처음 실행 때 SmartScreen 경고가 뜰 수 있다.

## 범위 밖 / Not yet
화면 확장(가상 디스플레이), AMD GPU 지표, QML 덱 연동(수신기 소켓 사용).
