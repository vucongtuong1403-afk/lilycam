# LilyCam — web xem camera các cửa hàng

Web nội bộ, có đăng nhập, gom toàn bộ đầu ghi camera của chuỗi (37 cơ sở, dữ liệu lấy từ
Lark Base **“List camera Lily”**) vào một chỗ: chọn cửa hàng → thấy lưới camera → bấm 1 ô là
xem **trực tiếp** ngay trong lưới (không cần bấm), chọn **2 / 4 / 6 / 8 / 10 camera** một lúc,
có **chế độ phóng to HD 1080p**. Không cần SmartPSS, không cần plugin ActiveX.

![Giao diện LilyCam](docs/app.png)

| Lưới 2 camera | Lưới 10 camera |
|---|---|
| ![2 camera](docs/two-up.png) | ![10 camera](docs/grid10.png) |

| Camera dọc (4 ô) | Phóng to HD | Trên điện thoại |
|---|---|---|
| ![Portrait](docs/portrait.png) | ![HD](docs/live.png) | ![Mobile](docs/mobile.png) |

---

## 1. Chạy nhanh

```bash
cd "$HOME/Camera xịn vãi "   # thư mục dự án (tên có dấu cách ở cuối)
docker compose up -d --build     # http://localhost:8790
```

Lần đầu build 5–10 phút (biên dịch Rust); các lần sau tức thì. Xem log / dừng:

```bash
docker compose logs -f --tail 50
docker compose down
```

Mở `http://localhost:8790` (trong LAN: `http://<IP-máy-chạy>:8790`).

Tài khoản mặc định: **admin** — mật khẩu lưu dạng hash scrypt trong `data/users.json`.

Quên mật khẩu: `docker compose exec lilycam ./lilycam --reset-password`.
Đổi cổng: sửa `ports` trong `docker-compose.yml`.

---

## 2. Lưới camera trực tiếp

- Chọn **2 / 4 / 6 / 8 / 10** ở góc phải tiêu đề cửa hàng — số cửa sổ xem cùng lúc.
  Lựa chọn được ghi nhớ cho các lần sau.
- **Tất cả ô đều chạy live** (luồng chính), không phải ảnh chụp. Ô nào đang phát có chấm xanh
  cạnh nhãn CAM.
- Cửa hàng nhiều camera hơn số ô → có **Trang 1/2, 2/2…** để xem tiếp.
- Lưới **luôn lấp đầy màn hình**: các ô đều nhau, kín chỗ, không phải cuộn lên xuống —
  chọn 2, 4, 6, 8 hay 10 đều cho một "tường camera" gọn trong một màn hình.
  Camera giữ đúng tỉ lệ (không cắt hình), nên camera dọc sẽ có viền hai bên.
- Ô nào lỗi kết nối sẽ **tự thử lại 2 lần** trước khi báo “Không có tín hiệu”.
- Camera dọc (corridor) tự đổi ô thành khung đứng cho khỏi bị viền đen.
- Bấm vào ô bất kỳ → mở **cửa sổ phát toàn màn hình** (video phủ kín cửa sổ, thanh điều khiển
  nổi bên trên), đóng lại thì lưới tự chạy tiếp.
- Mỗi ô có **nút loa riêng** ở góc phải chân ô: bật ô nào chỉ ô đó có tiếng, bật ô khác thì ô
  trước tự tắt (không bao giờ phát đồng loạt).

Băng thông mỗi ô lưới (đã thu nhỏ sẵn ở server):

| Số ô | Độ phân giải ô | fps | ~bitrate/ô | 10 ô |
|---|---|---|---|---|
| 2 | 960 px | 15 | 1,8 Mbps | — |
| 4 | 720 px | 15 | 1,1 Mbps | — |
| 6 | 640 px | 12 | 0,75 Mbps | 4,5 Mbps |
| 8 | 560 px | 12 | 0,6 Mbps | 4,8 Mbps |
| 10 | 480 px | 10 | 0,45 Mbps | 4,5 Mbps |

Đo thực tế trên i5-14400: 10 ô live cùng lúc ≈ **16–20% CPU** (khoảng 2,5 core), RAM không đáng kể.

### Âm thanh

- Âm thanh G.711 của đầu ghi được chuyển sang **AAC** để trình duyệt phát được.
- **Trong lưới:** nút loa nhỏ ở chân mỗi ô — bật ô nào nghe ô đó, bật ô khác thì ô cũ tự tắt.
- **Trong cửa sổ phóng to:** nút loa ở góc phải (hoặc phím **M**).
- Camera/đầu ghi không có micro: bấm loa khoảng 3 giây sau sẽ báo “Camera này không có âm thanh”
  và tự tắt tiếng.
- Trình duyệt chặn tự phát tiếng nên luôn phải bấm nút loa một lần.

![Nút loa](docs/audio.png)

### Vừa khung / Đầy khung

- Mặc định **vừa khung**: thấy **toàn bộ** khung hình, không cắt (camera dọc sẽ có viền đen hai bên).
- Nút **⤢** ở góc phải (hoặc phím **V**) bật **đầy khung** — hình phủ kín cửa sổ nhưng **cắt bớt**
  phần thừa (camera dọc bị cắt trên/dưới). Lựa chọn được ghi nhớ.
- Camera dọc khi bật đầy khung sẽ hiện nhắc: *“Camera dọc — đang cắt trên/dưới để đầy khung.
  Bấm V để xem đủ hình.”*

### Xem lại bản ghi (playback)

![Xem lại có timeline](docs/timeline.png)

- Nút **đồng hồ** ở góc phải cửa sổ xem (hoặc phím **P**) → chọn ngày/giờ hoặc bấm nhanh
  *30 phút trước / 1 giờ / 3 giờ / 8:00 hôm nay / 8:00 hôm qua*.
- Thanh **XEM LẠI** có **timeline 24 giờ**: đoạn xanh = có bản ghi, vạch vàng = vị trí đang phát.
  Bấm/kéo trên timeline để tua tới giờ cần xem; nếu rơi vào khoảng trống, web tự nhảy tới đoạn
  gần nhất và báo. Nút **‹ ›** đổi ngày, **Chọn giờ** để nhập chính xác, **Về live** trở lại.
  Dữ liệu đoạn ghi lấy qua NetSDK (`CLIENT_QueryRecordFile`), cache 5 phút.
- Điều khiển: **⏸ tạm dừng / phát tiếp** (hoặc phím **Space**), **tốc độ 0.5× / 1× / 1.5× / 2× / 4×**,
    **✂ Cắt clip** để tải đoạn đang chọn về máy dạng MP4 1080p.
- **Tiếng khi xem lại**: nút loa bật/tắt tiếng của chính đoạn ghi. Bản ghi Dahua chứa khối âm
  thanh riêng (`0xf0`, G.711 A-law 8 kHz mono); server chuyển sang AAC 64 kbps mono rồi ghép vào
  segment HLS, nên không cần thêm kết nối nào tới đầu ghi. Đầu ghi **không ghi âm** (nhiều cơ sở
  tắt micro) thì nút loa tự chuyển sang trạng thái mờ với chú thích "Camera này không có âm thanh".
- Kỹ thuật: `bin/dahua-pb` mở phiên NetSDK tới đầu ghi và đẩy **nguyên khối DHAV** ra ống;
  ffmpeg đọc bằng demuxer `dhav` (tự bóc header 44 byte, tự đồng bộ lại sau mỗi khối) rồi
  đóng gói HLS 2 giây/segment. Không bóc header bằng tay, không dùng `-ss` (demuxer dhav bỏ qua).

**Cách phát:**

- Playlist kiểu **EVENT** (`#EXT-X-PLAYLIST-TYPE:EVENT`, không có `ENDLIST`): danh sách chỉ dài
  thêm, nên trình phát coi đây là bản ghi xác định độ dài — đổi tốc độ bằng `playbackRate` là
  đổi tốc độ thật, tạm dừng là `video.pause()`, không cần máy chủ mã hoá lại.
- Server đọc bản ghi nhanh gấp đôi thời gian thực (`-readrate 2`, `-readrate_initial_burst 8`)
  nên segment đầu ra sau ~2 giây và luôn có đệm phía trước để tua trong vùng đã tải.
- Cửa sổ tải mỗi phiên **60 phút** (`MAX_WINDOW` trong `rust/src/netsdk.rs`). Tua ra ngoài vùng
  đã tải thì server mở cửa sổ mới quanh mốc đó và **đóng ngay cửa sổ cũ cùng kênh** — không
  bỏ lại ffmpeg hay kết nối NetSDK nào.
- Mỗi phiên tạm nằm trong `data/hls/`, **tự xoá** khi đóng hoặc sau `IDLE_SECS` giây không xem.
- Chờ ban đầu ~2–5 giây (có ghi rõ trên màn hình).
- SDK kèm trong `sdk/` (~97 MB: `libdhnetsdk.so`, `libdhconfigsdk.so`, `libavnetsdk.so`…), helper C ở `bin/dahua-pb` (nguồn: `tools/dahua-pb.c`, build lại bằng `make -C tools`).
- ⚠️ Thư viện NetSDK lấy từ mirror công khai trên GitHub, **không phải bản phát hành chính thức từ Dahua** — nếu triển khai thương mại/cho khách hàng thì nên tải bản chính thức từ trang developer của Dahua và thay vào `sdk/lib`.

### Tốc độ mở camera

| Tình huống | Thời gian có hình |
|---|---|
| Ô lưới đang phát → bấm | **~0,1 giây** (bê nguyên video sang, không mở kết nối mới) |
| Rê chuột qua ô ≥ 0,5 giây rồi bấm | **~0,1 giây** (phiên HD đã làm nóng sẵn) |
| Bấm ngay khi ô chưa lên hình | **~0,6 giây** (ảnh MJPEG) — HD sau ~3 giây |

Cơ chế: poster lấy từ khung cuối của ô lưới, mở MJPEG ngay (không chờ dò tỉ lệ), giải phóng phiên
lưới của cửa hàng khi mở viewer, cache codec ra `data/codecs.json`, và làm nóng phiên HD khi hover.

---

## 3. Một chế độ hình: luồng chính

Trình xem (ô phóng to) **luôn mở luồng chính** (`subtype=0`) của đầu ghi — không còn nút HD/Nhẹ phải bấm.
Lưới nhiều ô lấy **luồng phụ** (`subtype=1`, thường 352×288 @ 7 fps) của đầu ghi: ô chỉ rộng
~300–450 px nên độ nét không khác, còn CPU server giảm khoảng 4 lần và đầu ghi không bị nghẽn upload.
Riêng lưới 2 ô vẫn dùng luồng chính (960 px) cho nét.

- HEVC → H.264 bằng ffmpeg `preset veryfast`, `crf 21–25`, thu nhỏ bằng lanczos (không phóng to),
  có B-frame và `aq-mode=2` (nét, ít nhiễu hơn hẳn cấu hình ultrafast cũ).
  Băng thông tham khảo: ô lưới ~0,7–1,2 Mbps, HD 1080p ~4–6 Mbps.
- Luồng chính không mở được (mạng yếu, đầu ghi từ chối) → ô đó **tự** hiện ảnh/MJPEG rồi
  thử lại luồng chính ở lần sau, không cần bấm gì.
- Mỗi phiên = 1 tiến trình `bin/ffmpeg` (~0,2 core cho ô 720p, ~0,5–1 core cho HD 1080p).
  Tối đa **14 phiên** (`MAX_STREAMS`, đặt trong `docker-compose.yml`; code mặc định 20).
  Khi đủ 14 phiên, ô mới hiện “Chưa có” thay vì đuổi phiên vừa mở — đuổi–mở vòng tròn
  từng sinh hơn 1.200 tiến trình ffmpeg trong 3 giờ.

### Chế độ ngủ (tiết kiệm băng thông)

- Mở web **không tự chạy camera nào**: chỉ khi bấm vào một cửa hàng thì lưới của cửa hàng đó mới mở luồng.
- **Rời cửa hàng, đóng cửa sổ xem hoặc ẩn tab** → gọi `POST /api/sleep/{store}`, đóng **toàn bộ** phiên
  của cửa hàng đó (lưới, HD, xem lại): ffmpeg tắt, kết nối RTSP tới đầu ghi đóng, thư mục tạm xoá.
  Nhờ vậy camera không ai xem không chiếm CPU/băng thông, tài nguyên dồn cho cửa hàng đang xem.
- Không ai gọi playlist quá **2 phút** → phiên tự ngủ theo `IDLE_SECS` (mặc định 120, code mặc định 90).
  Phiên **xem lại** giữ lâu hơn (`PB_IDLE`, mặc định 240) vì người dùng hay dừng hình để xem kỹ.
- Mở cửa sổ xem một camera → `POST /api/release/{store}?keep={ch}`: đóng phiên lưới **và** phiên HD của
  kênh khác, chỉ giữ đúng kênh đang phóng to. Chuyển kênh trong cửa sổ xem cũng gọi lại lệnh này.
- Chuyển sang xem lại bản ghi → cũng ngủ hoá phiên live của cửa hàng để đầu ghi chỉ phục vụ 1 phiên.
- Khi đủ số phiên tối đa thì phiên **lâu không ai xem nhất** bị đuổi trước.
- Thay bằng ffmpeg khác: đặt `FFMPEG=/usr/bin/ffmpeg` trong `environment` của `docker-compose.yml`.

### Tỉ lệ khung hình

Ô **Tỉ lệ** ở góc dưới-trái cửa sổ xem: `Full win` (phủ kín, cắt bớt), `1:1`, `4:3`, `5:4`, `4:5`, `16:9`, `9:16`.
Chọn xong là hình ép đúng tỉ lệ đó và **ghi nhớ** cho lần sau (lưu trong trình duyệt).

### Cửa sổ xem luôn chạy luồng chính

- Mở camera là mở **luồng chính** (`/hls/hd/...`), không còn tự chuyển sang MJPEG.
- Trong lúc chờ, khung hình hiển thị là ảnh tĩnh gần nhất (không mở thêm kết nối nào tới đầu ghi).
- Luồng chính lỗi/chậm → tự **thử lại 2 lần** rồi mới tạm hạ xuống chế độ nhẹ.

### Thanh công cụ trong cửa sổ xem

| Nút | Việc |
|---|---|
| 🔍 | **Kính lúp**: bấm để phóng to 1,5× → 2× → 3× → về 1×; khi đang zoom thì **kéo chuột để di chuyển**, lăn chuột (hoặc Ctrl+lăn) để đổi mức |
| ▦ | **Vùng cảnh báo**: mở lưới ô vuông phủ lên hình, bấm/kéo để chọn vùng cần theo dõi, **Lưu vùng cảnh báo** (lưu vào `data/zones.json` theo từng camera) |
| ✛ | **PTZ**: bảng điều khiển 8 hướng + dừng + zoom ±, giữ chuột để quay liên tục, có thanh tốc độ 1–8 (gọi `/cgi-bin/ptz.cgi` của đầu ghi Dahua) |
| ⏱ | Xem lại bản ghi (chọn ngày/giờ + timeline 24 giờ) |
| 🔊 | Bật/tắt tiếng |
| 📷 | **Chụp ảnh** → mở hộp thoại ghi lỗi: khoanh vùng lỗi trên ảnh (chữ nhật/elip, hoàn tác được), chọn **DANH MỤC SỰ CỐ**, **HẠNG MỤC 5S**, viết **MÔ TẢ SỰ CỐ** → bấm **Gửi vào Giám sát tháng** là ghi luôn một dòng mới lên Lark (tuần tự tính theo ngày chụp, ảnh đã khoanh vùng được đính kèm), rồi mở tab cửa hàng |
| ✕ | Đóng |

**Nhấp đúp chuột trái** vào cửa sổ cam = phóng to / thu nhỏ toàn màn hình.
Phím tắt: `Z` kính lúp · `P` xem lại · `Space` tạm dừng/phát tiếp khi xem lại ·
`M` tiếng · `C` chụp ảnh · `S` lưu ảnh · `F` toàn màn hình · `←/→` đổi camera · `Esc` đóng.

### Cấu hình nút Chụp ảnh (Lark "Giám sát tháng")

`data/lark.json` giữ base/table/bảng trường; ảnh lưu ở `data/captures/YYYY-MM-DD/`.
Việc ghi lên Lark dùng `bin/lark-cli` với tài khoản người dùng, nên cần cấp quyền **một lần**.

> **Trạng thái đăng nhập là RIÊNG của LilyCam.** Container chạy với `HOME=/app/data/lark-home`,
> nên lark-cli đọc/ghi token ở `data/lark-home/.lark-cli` + `data/lark-home/.local/share/lark-cli`
> (nằm trong volume `./data`, backup cùng dữ liệu). Compose **không** mount `~/.lark-cli` của máy:
> nhiều project dùng chung một state thì refresh-token của nhau bị thu hồi và hay gặp lỗi 429
> rate-limit. Đăng nhập lại cho LilyCam (sau khi đổi máy/volume) bằng:
>
> ```bash
> docker exec lilycam /app/bin/lark-cli auth login --domain base,im,drive --no-wait --json
> docker exec lilycam /app/bin/lark-cli auth login --device-code <device_code> --json
> docker exec lilycam /app/bin/lark-cli auth status --json
> ```

```bash
bin/lark-cli auth login --scope "bitable:app base:record:create base:field:read drive:drive"
```

Cấp xong, mỗi lần bấm 📷 là một dòng mới xuất hiện trong bảng *Giám sát tháng* (kèm ảnh và
tuần tự chọn theo ngày chụp). Trường **CƠ SỞ** gán theo nhóm chat của cửa hàng — lấy từ bảng
*Danh mục trưởng bộ phận* (`tbl0QTtu2Ne6UUa9`). Nếu chọn danh mục **5S** hoặc **4C** thì
**NGƯỜI CHỊU TRÁCH NHIỆM** được điền sẵn cửa hàng trưởng của cơ sở đó.

Sau khi tạo dòng, web **mở thẳng tab (view) của đúng cửa hàng** để gõ danh mục lỗi/mô tả ngay trên bảng
(không mở hộp chi tiết bản ghi). Bản đồ cơ sở → tab và cơ sở → nhóm chat nằm ở
`data/lark-views.json` và `data/lark-chats.json`; thêm/đổi cơ sở, tab hay cửa hàng trưởng bên Lark
thì chạy lại:

```bash
node tools/lark-sync.js
# data/lark-views.json — 36/38 cơ sở có tab riêng   (Lily Home, Kho tổng HCM dùng tab "Tổng hợp")
# data/lark-chats.json — 38/38 cơ sở có nhóm chat, 35 có người chịu trách nhiệm
```

Script gọi `lark-cli` trong container đang chạy (`docker exec lilycam /app/bin/lark-cli`), nên
không cần đăng nhập lại trên máy. Server cũng tự đọc bảng danh mục lúc khởi động và mỗi lần chụp,
nên tệp ánh xạ chỉ để chốt sẵn và xem báo cáo cơ sở nào còn thiếu.

Muốn mở chi tiết bản ghi thay vì bảng thì đặt `"open": "record"` trong `data/lark.json`.

Ảnh luôn được lưu ở `data/captures/` nên không mất dữ liệu kể cả khi Lark lỗi.

---

## 4. Cách hoạt động tổng thể

```
Trình duyệt ──► LilyCam (Rust) ──HTTP Digest──► Ảnh JPEG (lưới camera)
     │                │
     │                └──RTSP───────────────► ffmpeg ──► HLS (xem HD)
     └── chỉ nhận ảnh / video, không thấy IP – tài khoản – mật khẩu camera
```

Server giữ toàn bộ thông tin đăng nhập camera; trình duyệt chỉ thấy `/api/snap`,
`/api/stream`, `/hls/...`.

Mỗi ô lưới là một phiên HLS riêng (`/hls/g4/...`, `g6`, `g10`…) do server thu nhỏ sẵn;
ô phóng to dùng `/hls/hd/...` giữ nguyên độ phân giải. Lưới 4 ô trở lên lấy **luồng phụ**
(`subtype=1`) của đầu ghi — ô chỉ ~300 px nên không cần 1080p, đổi lại CPU server giảm ~4 lần
và đầu ghi không bị nghẽn upload; lưới 2 ô dùng luồng chính. Đầu ghi nào không mở được luồng
phụ thì server tự thử luồng chính rồi nhớ luồng còn sống cho lần sau.
Tối đa 14 phiên cùng lúc (`MAX_STREAMS`); rời cửa hàng/ẩn tab là phiên của cửa hàng đó đóng ngay (`POST /api/sleep/{store}`), phiên không ai xem tự tắt sau 2 phút (`IDLE_SECS`).

---

## 5. Bảo mật

| Hạng mục | Cách làm |
|---|---|
| Đăng nhập | Mật khẩu hash **scrypt** (N=16384), so sánh timing-safe |
| Phân quyền | `data/users.json`: tài khoản có trường `allowed` chỉ thấy cơ sở / kênh trong danh sách; không có trường này thì thấy tất cả |
| Phiên | Cookie `HttpOnly; SameSite=Lax`, ký **HMAC-SHA256**, hết hạn sau 12 giờ |
| Đổi mật khẩu | `POST /api/password` (nút menu góc phải) — kiểm mật khẩu hiện tại, tối thiểu 6 ký tự, giữ nguyên phạm vi `allowed` của tài khoản |
| Chống dò | 10 lần / 10 phút mỗi IP, 8 lần / 10 phút mỗi tài khoản + delay 350 ms |
| Header | CSP chặt (kể cả `worker-src blob:` cho hls.js), `X-Frame-Options: DENY`, `nosniff` |
| Dữ liệu | Mật khẩu camera chỉ ở `data/cameras.json` (quyền 600) trên máy chủ |
| API | Mọi endpoint camera (ảnh, HLS, PTZ, xem lại, chụp, cấu hình) đều cần phiên hợp lệ; chỉ `/api/login`, `/api/logout`, `/api/health`, `/api/capture/status` để mở |
| Cơ sở mất kết nối | Vòng quét nền 15 phút đánh dấu, chặn mở phiên trong 3 phút để không đốt CPU; nút **Thử lại** mở chặn ngay. Hộp thoại Sức khỏe ghi rõ lý do: *mất điện/mất mạng*, *sai mật khẩu hoặc đang bị khoá*, hay *chưa có DDNS* |
| Sai mật khẩu | Đầu ghi Dahua khoá tài khoản 300 s sau 5 lần sai. LilyCam chỉ đọc **mã 401 thật** từ ffmpeg/Digest (không đoán theo chuỗi lỗi mạng), và phải sai **2 lần liên tiếp** (`AUTH_STRIKES`) mới tạm nghỉ 30 phút (`AUTH_BACKOFF`) — một lần trục trặc không làm cả lưới báo "Không có tín hiệu". Sửa mật khẩu trong `data/cameras.json` (hoặc bấm Thử lại) để xoá cờ nghỉ |

**Nên làm thêm:**

1. Đổi mật khẩu ngay sau lần đăng nhập đầu (menu góc phải → Đổi mật khẩu).
2. Không mở cổng 8790 ra Internet trực tiếp. Xem từ xa: dùng **Tailscale**
   (`tailscale up` trên máy chạy web, điện thoại cài Tailscale → mở `http://<tailscale-ip>:8790`)
   hoặc **Cloudflare Tunnel** có Access/OTP.
3. Nếu buộc phải qua Internet: đặt sau reverse proxy HTTPS (Caddy/Nginx) và gửi header
   `X-Forwarded-Proto: https` để cookie có cờ `Secure`.
4. `chmod 600 data/*.json data/.session-secret`.

---

## 6. Cập nhật danh sách từ Lark

Dữ liệu nằm ở `data/cameras.json`. Khi bảng Lark thay đổi:

```bash
node sync-lark.js         # dùng lark-cli đã đăng nhập trên máy này
```

Script chỉ cập nhật tên / đơn vị / số camera / gói cước / SN / hợp đồng và **giữ nguyên**
host – cổng – mật khẩu đang dùng (đã kiểm tra thực tế), trừ cơ sở mới.

Sửa tay: chọn cơ sở → nút **bút chì** → sửa địa chỉ / cổng / tài khoản / mật khẩu / số camera.

Cấu hình nguồn: `data/source.json`.

---

## 7. Cấu trúc

```
Camera xịn vãi /
├── Dockerfile, docker-compose.yml   # bản chính: Rust + Docker
├── rust/src/           # server Rust (axum): API, HLS, Dahua, NetSDK, Lark
├── public/             # giao diện (index.html, styles.css, app.js, hls.light)
├── bin/ffmpeg          # ffmpeg static (kèm sẵn)
├── bin/dahua-pb        # helper NetSDK (xem lại bản ghi)
├── bin/lark-cli        # CLI gửi ảnh sang Lark
├── sdk/lib/            # Dahua NetSDK (Linux x64)
├── data/               # dữ liệu thật (không commit)
│   ├── cameras.json    # 37 cơ sở: host, cổng, user, pass, số camera
│   ├── users.json, source.json, .session-secret
│   └── hls/, pb/       # thư mục tạm của ffmpeg (tự dọn)
├── legacy/             # bản Node.js cũ + bộ đóng gói portable (tham chiếu)
└── tools/              # backup.sh, bench, script phụ
```

Yêu cầu: Docker (hoặc Docker Desktop trên Windows) — image đã kèm ffmpeg, NetSDK, lark-cli.
Không cần cài Node.js, ffmpeg hay SDK lên máy.

---

## 8. Đo hiệu năng & theo dõi

```bash
python3 tools/bench.py --port 8790 --hd 8 --token "$TOKEN"   # đo DNS/TCP/snapshot/HD
curl -s -H "Cookie: lilycam_sid=$TOKEN" localhost:8790/api/stats   # phiên đang chạy, RAM, codec
docker compose restart lilycam                                # khởi động lại container
```

### Giải mã / mã hoá bằng GPU (VAAPI)

Mỗi phiên xem là một ffmpeg đọc RTSP rồi xuất HLS. Nếu máy có GPU Intel và
`/dev/dri/renderD128` được truyền vào container (mục `devices` + `group_add` trong
`docker-compose.yml`), LilyCam giải mã **và** mã hoá ngay trên GPU:

```
-hwaccel vaapi -hwaccel_output_format vaapi … -vf fps=15,scale_vaapi=w=640:h=-2 -c:v h264_vaapi
```

Lúc khởi động chương trình tự thử encode 0,2 giây rồi in ra một trong hai dòng:

```
  Giải mã/mã hoá: VAAPI (/dev/dri/renderD128)
  Giải mã/mã hoá: libx264 (không có GPU hoặc VAAPI=0)
```

Không có GPU thì tự động quay về libx264, không cần sửa gì. Tắt tay bằng `VAAPI: "0"`
trong `docker-compose.yml`, hoặc đổi thiết bị bằng `VAAPI_DEV`.

Đo trên i5-14400, **6 ô lưới `g6` + 1 ô phóng to `hd`** (luồng phụ 352×288 @ 7 fps):

| | CPU cả container | Nhiệt độ CPU |
|---|---|---|
| libx264 (không GPU) | **~35 %** (24–68 %) | 52–53 °C |
| libx264, 6 ô lưới cùng một cơ sở, preset `ultrafast` crf 27–29 (hiện tại) | **~70 %** (~12 %/ô) | 47 °C |
| libx264, 6 ô lưới cùng một cơ sở, preset `veryfast` crf 24 | 141 % (đo 2026-11-18) | 55 °C |
| libx264 khi lưới lấy luồng chính (trước đây) | 151–371 % | 57–92 °C |
| VAAPI | **23–45 %** | **38–56 °C** |

Ghi chú: ô lưới (4 ô trở lên) mã hoá bằng `ultrafast` + `crf 27–29` + `bicubic`, đo được
giảm ~49 % CPU so với `veryfast` + `crf 24` + `lanczos`; file segment to hơn ~13 % nhưng ở
cỡ ô 300–450 px thì không phân biệt được bằng mắt. Ô phóng to (`hd`) và lưới 2 ô vẫn dùng
`veryfast` + `crf 21–22` để giữ nét.

Ghi chú: máy này hiện **không có VAAPI** (`/dev/dri/renderD128` là card NVIDIA GT 720,
trong khi iGPU Intel bị tắt trong BIOS). Bảng trên đo ở chế độ libx264 để so sánh.

Hình ảnh và âm thanh không đổi (vẫn H.264 Main, cùng bitrate); xem lại bản ghi và
cắt clip cũng dùng GPU.

Báo cáo mới nhất: [docs/bao-cao-hieu-nang.md](docs/bao-cao-hieu-nang.md) · dữ liệu thô: `docs/bench.json`.

## 9. Xử lý sự cố

| Hiện tượng | Nguyên nhân / cách xử lý |
|---|---|
| Ô camera “Không có tín hiệu”, banner đỏ | Đầu ghi mất mạng, DDNS sai, cổng forward đóng. Bấm **Thử lại** hoặc sửa bằng nút bút chì |
| HD cứ tự về “Nhẹ” | Đầu ghi không mở RTSP 554, mạng yếu, hoặc trình duyệt không có H.264 (Chromium thuần). Dùng Chrome/Edge/Safari |
| Lần đầu mở HD chậm 4–6 giây | ffmpeg phải dò codec + chờ keyframe; các lần sau nhanh hơn |
| Máy nóng / CPU cao | Bật VAAPI (xem mục 8) — giảm ~10 lần CPU. Không có GPU thì giảm `MAX_STREAMS` hoặc chọn lưới ít ô. Lưới từ 6 ô **không** làm nóng sẵn phiên HD khi rê chuột (mỗi phiên HD ~35 % CPU); muốn phóng to thì bấm vào ô |
| Nhiệt vẫn cao dù VAAPI | Log có `[thermal] …°C ≥ 90°C (30 s), LilyCam dùng X% CPU → giảm còn N phiên`. Watchdog chỉ cắt khi nhiệt ≥ `TEMP_HOT` suốt 30 s **và** LilyCam đang dùng ≥ `TEMP_OWN_CPU` % CPU (mặc định 150 %); nóng do trình duyệt thì chỉ cắt ở `TEMP_CRIT` (92 °C). `GET /api/stats` có `cpuPct` và `cpuTempC` để xem trực tiếp |
| Máy lag rồi tự khởi động lại, `journalctl -k` có `invoked oom-killer` | Hết RAM do shmem/GPU (i915) chứ không phải nhiệt CPU. Compose phải có `mem_limit: 6g` + `shm_size: 512m` để container tự chết trong cgroup. Kiểm tra: `docker stats lilycam`, `grep Shmem /proc/meminfo` |
| Mở lưới báo “Chưa có” dù camera sống | Đã đủ `MAX_STREAMS` phiên và mọi phiên đều mới mở. Log có `[hls] đủ 14 phiên, không mở thêm …`; chờ 1–2 phút hoặc tăng `MAX_STREAMS` |
| Một kênh báo “Chưa có” trong khi các kênh khác cùng đầu ghi vẫn xem được | Kênh đó hỏng một luồng nhưng luồng kia còn sống: server tự thử luồng còn lại (log có `[hls] … hỏng luồng 1 → thử luồng 0 (subtype=0)`) và nhớ cho lần mở sau. Nếu cả hai luồng cùng chết thì kênh không có tín hiệu — kiểm tra camera/nguồn tại chỗ |
| Ảnh chụp (snapshot) trắng hoặc 502 nhưng xem live vẫn được | Sai cổng web của đầu ghi trong `data/cameras.json` (ví dụ cấu hình 8181 nhưng cổng mở là 81). Dò cổng rồi sửa `port`, khởi động lại container |
| Lưới 10 ô bị giật | Băng thông upload của cửa hàng không đủ 10 luồng — chọn 4 hoặc 6 ô |
| Ảnh có giờ lệch | Giờ do đầu ghi đóng dấu (OSD), không phải của web — cần chỉnh đồng hồ trên đầu ghi |
| Quên mật khẩu | `docker compose exec lilycam ./lilycam --reset-password` |
| Chụp ảnh báo “Đã lưu ảnh nhưng chưa gửi được Lark” | Compose phải có `HOME: /app/data/lark-home` (state RIÊNG của LilyCam, nằm trong `./data`) và **không** mount `~/.lark-cli` của máy — dùng chung state với project khác sẽ bị thu hồi refresh-token / lỗi 429. Kiểm tra: `docker exec -e HOME=/app/data/lark-home lilycam /app/bin/lark-cli base +record-list --base-token … --table-id … --limit 1 --format json --as user` phải trả `"ok": true` |
| Ảnh không lên base dù log không báo lỗi | Từ 03/12/2026 giao diện có **banner đỏ** ngay dưới thanh tiêu đề khi lark-cli mất đăng nhập: “Ảnh chụp KHÔNG gửi được lên Giám sát tháng…” kèm nút **Cách sửa** / **Kiểm tra lại**. Server kiểm tra token lúc khởi động và mỗi 15 phút (`GET /api/capture/status` → `health`), nên không còn im lặng nữa |
| Banner đỏ báo “lark-cli chưa đăng nhập” | Token Lark hết hạn hoặc keychain mất. Bấm **Cách sửa** để xem đúng 5 lệnh (`auth login --no-wait` → quét QR → `auth login --device-code` → `auth status` → **Kiểm tra lại**). Ảnh vẫn lưu trong `data/captures/` để gửi bù |
| Ảnh đã chụp nhưng chưa lên base, muốn gửi bù | Ảnh nằm ở `data/captures/<ngày>/<cơ sở>-cam<kênh>-<giờ>.jpg` — sau khi đăng nhập lại Lark là gửi được ngay, không cần chụp lại |

---

## Quy tắc khi chụp ảnh gửi Giám sát tháng (cập nhật 05/11/2026)

1. Bấm **📷** → hộp thoại hiện ảnh đang xem, có 3 công cụ đánh dấu:
   - **▭ Khoanh vùng**, **◯ Khoanh tròn**, **➜ Mũi tên chỉ lỗi** (kéo từ điểm bắt đầu tới đúng chỗ vi phạm),
   - **↶ Hoàn tác** / **Xoá hết**; ảnh gửi lên là ảnh đã đánh dấu.
2. **DANH MỤC SỰ CỐ** để trống cho bạn tự chọn — có 2 nút chọn nhanh **Lỗi 5S** / **Lỗi 4C**.
3. Tự động điền theo danh mục:

   | Danh mục | NGƯỜI CHỊU TRÁCH NHIỆM | NHẬN XÉT CỦA GIÁM SÁT VIÊN |
   |---|---|---|
   | VỆ SINH 5S / 4C | tự gắn **cửa hàng trưởng (CHT)** của cơ sở | để trống |
   | Lỗi khác | để trống | “Trưởng bộ phận note tên người chịu trách nhiệm” |

4. **Không** tự tích “Đã gửi sự cố” và không tự bấm nút “Gửi sự cố” — người dùng tự làm để automation
   định tuyến tới GSV duyệt.

Dữ liệu CHT lấy từ `data/stores.json` (danh mục cơ sở của công cụ 5S, 35/35 cơ sở có `cht_id`);
`data/dm.ndjson` chỉ còn là nguồn dự phòng (26/37 cơ sở).


---

## Cấu trúc kho mã (cập nhật 05/11/2026)

- `rust/` — mã nguồn server hiện tại (Rust, axum + tokio), đóng gói qua `Dockerfile`.
- `public/` — giao diện web.
- `data/` — dữ liệu thật (không đưa lên git): cameras, users, zones, captures…
- `legacy/` — **bản Node.js cũ**, chỉ để tham chiếu, không dùng để chạy.
- `tools/` — script phụ: `backup.sh`, `dahua-pb.c`, `bench*`.
