# Windows 트레이 커넥터
상태: 요구사항 및 통합 설계. 실행 파일 미구현.
기존 toss-connector CLI와 페어링은 그대로 운용한다.

- 기존 소스의 라이선스 또는 재사용 허락을 확인한 뒤 Rust core/CLI/Tauri 2 앱으로 분리한다. 검증 전 원본 소스를 이 저장소에 복제하지 않는다.
- 앱은 Windows GUI subsystem, single-instance, autostart 플러그인을 사용한다. 연결/대기/오류 상태에 맞춰 트레이 아이콘을 바꾸고 실제 상태 전환에만 한 번 알린다.
- 상태 창: 280×360, 테두리 없음, 트레이 근처, 포커스 이탈 시 숨김. 연결·지연·암호화, CPU/GPU/RAM/온도. 새 기기 연결과 설정만 제공.
- 트레이 메뉴: 상태, 열기, 일시정지/재개, 로그 폴더, 종료. 페어링은 기존 암호화 절차와 양쪽 코드 확인을 보존한다.
- 설정: 로그인 자동 시작, 지표 주기, 페어링 삭제, 명령 허용 목록, 하단 버전. 설정은 %APPDATA%/TossConnector/config.json, 로그는 %LOCALAPPDATA%/TossConnector/logs 최대 5개. 키는 Windows 자격 증명 관리자에 저장하고 평문 자동 복사 금지.
- 자동 재연결 백오프 최대 30초. CPU 온도는 HWiNFO 공유 메모리가 있을 때만 표시. 커널 드라이버 포함 금지.
- Windows에서 무콘솔 동작, DPAPI/자격 증명 관리자, 페어링 및 명령 거부를 검증한 뒤 MSI·포터블 빌드/캡처. 미서명 SmartScreen 가능성 명시.
Upstream: https://github.com/RFLXN/touch-oriented-stream-shell (91093b4a1d4657524d32b1b03e8f5db892ad540e)

## 독립 구현 방향
원본을 복제하거나 링크하지 않고 새 Rust 코어를 만든다. 전송은 표준 TLS, 인증은 기기별 등록과 갱신·폐기를 사용하고 자격 증명은 OS 저장소에 둔다. Windows 트레이와 CLI가 동일한 자체 코어를 사용한다. 기존 tossd와의 호환을 전제하지 않고 새 Debian 수신기와 나란히 검증한 뒤 전환한다. 현재 원본 커넥터 및 페어링에는 손대지 않는다.
