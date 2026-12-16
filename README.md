# NocFree Direct

Unofficial direct-dongle firmware for the NocFree & split keyboard, by Elsholtzia.

[한국어](#한국어) · [English](#english)

> **Unofficial. Use at your own risk.** Not made, checked or supported by the NocFree vendor.
> Provided "as is" under the MIT license, with no warranty.

---

## 한국어

### 무엇인가요

NocFree & (ANSI) 분할 키보드용 비공식 Rust 펌웨어입니다.

- 왼쪽과 오른쪽이 각각 2.4G 동글에 직접 BLE로 연결됩니다. 오른쪽 입력이 왼쪽을 거치지
  않습니다.
- 동글이 두 쪽의 입력을 하나의 USB 키보드로 합칩니다. 양쪽을 오가는 Shift·Cmd 조합이
  그대로 동작합니다.
- 반쪽에 USB 케이블을 꽂으면 그 반쪽은 유선 USB 키보드로 동작합니다.
- nRF52833, Embassy, nrf-softdevice S140 7.3.0 기반입니다.

### 먼저 읽어 주세요

- 제조사 공식 펌웨어가 아닙니다. 설치와 사용의 책임은 본인에게 있습니다.
- ANSI 한 세트(macOS)에서만 실제로 검증했습니다. ISO, JIS, KR 빌드는 없습니다.
- 아직 검증하지 않은 것: 배터리 수명, 장기 안정성, 사용 거리, 배터리 % 보정.
- 설치 전에 [RECOVERY.md](RECOVERY.md)와 아래 "복구"를 읽어 두세요.

### 기존 펌웨어와 다른 점

- 컴퓨터와 블루투스로 직접 연결하지 않습니다. 무선은 동글로만 연결됩니다. 프로필 전환이
  없습니다.
- 백라이트는 항상 꺼져 있습니다.
- 없는 기능: NocFree Link 키 리맵, Caps 홀드 레이어, 양쪽에 걸친 Fn 조합, OS 모드 전환
  (`Fn+M`, `Fn+N`), `Fn+1/2/3` 프로필, `Fn+I` 배터리 텍스트.
- 양쪽을 모두 USB로 연결하면 컴퓨터에는 키보드 두 대로 보입니다. macOS는 키보드 사이에
  Shift·Cmd를 공유하지 않으므로 Karabiner-Elements가 필요합니다. 무선(동글)에서는 필요
  없습니다.
- 배터리 잔량은 HID feature report로만 제공됩니다. 형식은 [DEVELOPMENT.md](DEVELOPMENT.md)에
  있습니다.

### 다운로드

[Releases](https://github.com/nonpapfif/nocfree-direct/releases)에서 받습니다. 같은 파일이
`firmware/` 폴더에도 있습니다.

| 파일 | 대상 | 용도 |
|---|---|---|
| `NocFreeDirect_ANSI_Left.uf2` | 왼쪽 | UF2 드라이브 복사 |
| `NocFreeDirect_ANSI_Right.uf2` | 오른쪽 | UF2 드라이브 복사 |
| `NocFreeDirect_Dongle.uf2` | 동글 | UF2 드라이브 복사 (동글에서는 미확인, DFU 권장) |
| `NocFreeDirect_ANSI_Left_DFU.zip` | 왼쪽 | serial DFU |
| `NocFreeDirect_ANSI_Right_DFU.zip` | 오른쪽 | serial DFU |
| `NocFreeDirect_Dongle_DFU.zip` | 동글 | serial DFU |

세 부품(왼쪽, 오른쪽, 동글)을 모두 이 펌웨어로 바꿔야 합니다.

### 설치 (macOS에서 확인)

한 번에 한 부품씩 진행합니다.

1. `adafruit-nrfutil`을 설치합니다: `python3 -m pip install adafruit-nrfutil==0.5.3.post16`
2. 부품을 USB로 연결하고 시리얼 포트를 찾습니다. 연결 전후로 `ls /dev/cu.usbmodem*`를
   비교하세요. 다른 부품의 포트를 건드리지 않도록 주의하세요.
3. 포트를 1200 baud로 열어 부트로더로 들어갑니다:
   `stty -f /dev/cu.usbmodemXXXX 1200`
4. 몇 초 기다린 뒤 그 부품의 DFU 파일을 보냅니다. 바로 실행하면 실패할 수 있습니다.

   ```text
   adafruit-nrfutil dfu serial --package NocFreeDirect_ANSI_Left_DFU.zip \
     --port /dev/cu.usbmodemXXXX --baudrate 115200
   ```

5. `Device programmed.`가 나오고 부품이 `NocFree Direct Left`(`Right`, `Dongle`)로 다시
   나타나면 성공입니다.

이 펌웨어가 설치된 뒤에는 반쪽을 더 쉽게 업데이트할 수 있습니다. 왼쪽은 `Fn+5`, 오른쪽은
`Fn+0`을 3초 누르면 `NocFree &` 드라이브가 나타납니다. 맞는 UF2 파일을 복사하면 됩니다:
`cp -X NocFreeDirect_ANSI_Left.uf2 "/Volumes/NocFree &/"`. 복사 후 드라이브가 사라지며
"디스크를 꺼내지 않았다"는 경고가 뜨는데, 정상입니다.

Windows와 Linux도 같은 순서이지만 포트 이름이 다르고, 직접 테스트하지는 않았습니다.

### 페어링

- 처음 설치한 반쪽은 USB를 빼면 스스로 페어링 모드가 되고 동글과 연결됩니다. 연결되지
  않으면 아래 키로 다시 페어링하세요.
- 다시 페어링하려면 왼쪽은 `Fn+Tab`, 오른쪽은 `Fn+Backspace`를 5초 누릅니다.
- 페어링 중에는 왼쪽 파란 LED(오른쪽 빨간 LED)가 1초마다 짧게 깜빡입니다. 120초 뒤 멈추며,
  키를 누르면 다시 시작합니다.

### 키

| 키 | 동작 |
|---|---|
| `Fn+Esc` (왼쪽) | 왼쪽 재시작 |
| `Fn+5` (왼쪽), `Fn+0` 또는 `Fn+Delete` (오른쪽), 3초 | 그 반쪽 UF2 부트로더 |
| `Fn+Tab` (왼쪽), `Fn+Backspace` (오른쪽), 5초 | 그 반쪽 다시 페어링 |
| `Fn+F1..F12` | 미디어, 볼륨, 밝기, 브라우저 키 |
| Caps Lock | 일반 키 (홀드 기능 없음) |

Fn은 같은 반쪽의 키에만 적용됩니다.

### 전원

- 배터리로 쓸 때 마지막으로 새 키를 누른 뒤 10분이 지나면 그 반쪽은 동글 연결을 끊고
  대기합니다. 누르고 있는 키나 키를 떼는 동작은 시간을 늘리지 않습니다.
- 대기 중에도 전원은 켜져 있습니다. 키를 누르면 재부팅 없이 바로 다시 연결합니다.
- 깨울 때 누른 키는 버리지 않습니다. 5초 안에 다시 연결되면 그 키와 이어서 누른 키를
  순서대로 보냅니다. 5초가 넘으면 지금 누르고 있는 상태만 보냅니다.
- 더 깊은 절전(System OFF)은 없습니다. 깨울 때 재부팅이 느려서 뺐습니다.
- USB 전원이 있으면 대기하지 않습니다.
- 대기 중 소모 전력과 다시 연결되는 시간은 아직 측정하지 않았습니다. 깨운 키가 항상
  입력되는지도 아직 확인 중입니다.

### 복구

- 이 펌웨어에서는 1200 baud 포트 열기나 `Fn+5`/`Fn+0` 3초로 언제든 부트로더에 들어갈 수
  있습니다. 자세한 내용은 [RECOVERY.md](RECOVERY.md)(영어)에 있습니다.
- 동글의 페어링 정보를 지우려면 동글 포트를 2400 baud로 엽니다.
- 기존 펌웨어로 돌아가려면 제조사의 공식 펌웨어 파일을 같은 serial DFU 순서로 세 부품
  모두에 설치합니다. 공식 파일은 이 저장소에 포함되어 있지 않습니다. 이 복구 방법은 이
  프로젝트에서 아직 실제로 해 보지 않았습니다.
- PCB의 패드를 함부로 쇼트하지 마세요.

### 직접 빌드

`python3 -B tools/build_release.py --layout ANSI --dongle`. 필요한 도구와 설계 설명은
[DEVELOPMENT.md](DEVELOPMENT.md)에 있습니다. 같은 커밋은 같은 UF2 SHA-256을 만듭니다.

---

## English

### What it is

Unofficial Rust firmware for the NocFree & (ANSI) split keyboard.

- Each half connects straight to the 2.4G dongle over BLE. Right-half input does not pass
  through the left half.
- The dongle merges both halves into one USB keyboard, so Shift and Cmd work across halves.
- A half with a USB cable plugged in works as a wired USB keyboard.
- Built on nRF52833, Embassy and nrf-softdevice S140 7.3.0.

### Read this first

- This is not vendor firmware. You install and use it at your own risk.
- Tested on real hardware with one ANSI set on macOS only. There are no ISO, JIS or KR builds.
- Not yet verified: battery life, long-run stability, range, battery percent calibration.
- Read [RECOVERY.md](RECOVERY.md) and "Recovery" below before you install.

### Differences from the stock firmware

- No direct Bluetooth to the computer. Wireless goes through the dongle only. No profiles.
- The backlight is always off.
- Not included: NocFree Link remapping, the Caps hold layer, Fn combos across halves, OS mode
  switching (`Fn+M`, `Fn+N`), `Fn+1/2/3` profiles, the `Fn+I` battery text.
- With both halves on USB the computer sees two keyboards. macOS does not share Shift and Cmd
  between keyboards, so you need Karabiner-Elements. Wireless (dongle) mode does not need it.
- Battery percent is available only as an HID feature report. See
  [DEVELOPMENT.md](DEVELOPMENT.md) for the format.

### Download

Get the files from [Releases](https://github.com/nonpapfif/nocfree-direct/releases). The same
files are in the `firmware/` folder.

| File | Part | Use |
|---|---|---|
| `NocFreeDirect_ANSI_Left.uf2` | left | copy to the UF2 drive |
| `NocFreeDirect_ANSI_Right.uf2` | right | copy to the UF2 drive |
| `NocFreeDirect_Dongle.uf2` | dongle | copy to the UF2 drive (not checked on the dongle; use DFU) |
| `NocFreeDirect_ANSI_Left_DFU.zip` | left | serial DFU |
| `NocFreeDirect_ANSI_Right_DFU.zip` | right | serial DFU |
| `NocFreeDirect_Dongle_DFU.zip` | dongle | serial DFU |

All three parts (left, right, dongle) must run this firmware.

### Install (checked on macOS)

Do one part at a time.

1. Install `adafruit-nrfutil`: `python3 -m pip install adafruit-nrfutil==0.5.3.post16`
2. Connect the part over USB and find its serial port. Compare `ls /dev/cu.usbmodem*` before and
   after you plug it in. Do not touch the port of another part.
3. Open the port at 1200 baud to enter the bootloader:
   `stty -f /dev/cu.usbmodemXXXX 1200`
4. Wait a few seconds, then send that part's DFU file. Starting at once can fail.

   ```text
   adafruit-nrfutil dfu serial --package NocFreeDirect_ANSI_Left_DFU.zip \
     --port /dev/cu.usbmodemXXXX --baudrate 115200
   ```

5. Success is `Device programmed.` and the part coming back as `NocFree Direct Left` (`Right`,
   `Dongle`).

Once this firmware is installed, halves are easier to update. Hold `Fn+5` on the left or `Fn+0`
on the right for 3 seconds and a `NocFree &` drive appears. Copy the matching UF2 to it:
`cp -X NocFreeDirect_ANSI_Left.uf2 "/Volumes/NocFree &/"`. The drive then disappears and macOS
warns that it was not ejected. That is expected.

Windows and Linux use the same steps with different port names. They were not tested.

### Pairing

- A freshly installed half enters pairing mode by itself when USB is unplugged and connects to
  the dongle. If it does not connect, pair it again as below.
- To pair again, hold `Fn+Tab` on the left or `Fn+Backspace` on the right for 5 seconds.
- While pairing, the left blue LED (right red LED) blinks briefly once a second. It stops after
  120 seconds; a key press starts it again.

### Keys

| Key | Action |
|---|---|
| `Fn+Esc` (left) | restart the left half |
| `Fn+5` (left), `Fn+0` or `Fn+Delete` (right), 3 s | UF2 bootloader of that half |
| `Fn+Tab` (left), `Fn+Backspace` (right), 5 s | pair that half again |
| `Fn+F1..F12` | media, volume, brightness, browser keys |
| Caps Lock | plain key (no hold function) |

Fn applies only to keys on the same half.

### Power

- On battery, 10 minutes after the last new key press a half drops the dongle link and waits.
  Held keys and key releases do not reset the timer.
- The half stays powered while it waits. A key press reconnects it without a reboot.
- The wake key is kept. If the link is back within 5 seconds, that key and the keys after it are
  sent in order. After 5 seconds only the keys held at that moment are sent.
- There is no deeper sleep (System OFF). It was removed because waking through a reboot was slow.
- On USB power nothing sleeps.
- Idle power draw and reconnect time have not been measured. Whether the wake key always
  arrives is still being checked.

### Recovery

- With this firmware you can always enter the bootloader with the 1200-baud port open or by
  holding `Fn+5` / `Fn+0` for 3 seconds. Details are in [RECOVERY.md](RECOVERY.md).
- To clear the dongle's pairings, open the dongle port at 2400 baud.
- To go back to stock, install the vendor's official firmware files on all three parts with the
  same serial DFU steps. The official files are not in this repository. This restore path has
  not been tried in this project yet.
- Do not short PCB pads.

### Build it yourself

`python3 -B tools/build_release.py --layout ANSI --dongle`. Tools and design notes are in
[DEVELOPMENT.md](DEVELOPMENT.md). The same commit gives the same UF2 SHA-256.

---

Based on [jhkim0218/Nocfree-and-ZMK-rust](https://github.com/jhkim0218/Nocfree-and-ZMK-rust)
(MIT). License: [MIT](LICENSE).
