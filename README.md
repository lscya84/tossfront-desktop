# Tossfront Desktop
- `Main.qml`: Debian/Qt Quick 터치 런처. 기존 장치의 tossd와 Windows 커넥터를 사용한다.
- `windows-connector/`: Windows Tauri 2 트레이 커넥터(독립 구현, TLS 1.3 + 지문 고정).
- `debian-hub/`: 토스프론트 쪽 수신기 `tossfront-hub`, 덱 화면용 로컬 소켓.
- `crates/proto`: 두 쪽이 함께 쓰는 프로토콜.
- 런처 시제품은 기존 toss-deck-pilot의 DaemonLink와 Pretendard에 의존한다. 페어링 데이터나 바이너리, 비밀번호는 이 저장소에 포함하지 않는다.
