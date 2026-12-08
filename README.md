# Tossfront Desktop

- `Main.qml`: Debian/Qt Quick 터치 런처.
- `hub_ui.py`: 런처와 수신기 사이의 루프백 전용 어댑터.
- `windows-connector/`: Windows Tauri 2 트레이 커넥터(TLS 1.3 및 지문 고정).
- `debian-hub/`: 토스프론트 수신기와 로컬 유닉스 소켓.
- `crates/proto`: PC·수신기 공통 프로토콜.
- [덱 편집기·스마트홈 설계](docs/DECK_EDITOR.md): PC 커넥터에서 버튼을 편집하고 수신기에 저장.

[2호기 적용 상태 및 재현 절차](docs/DEVICE-2.md)에서 호환 버전, 실행 방법, 운영 설정, 검증 범위를 확인할 수 있습니다. 장치별 페어링 데이터, 내부 주소, 로그, 영상 및 릴리스 바이너리는 저장소에 포함하지 않습니다.
