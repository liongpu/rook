# Goal đang active

User đã yêu cầu tạo goal hoàn thiện Rook và tiếp tục tự triển khai. Goal được
tạo trong thread ngày 14/12/2026, không đặt token budget hay lịch automation.
Không đánh dấu complete từ một checkpoint runtime/DOM hoặc microbenchmark.

Hướng bắt buộc: V8 cho JS/Wasm, browser core tự viết Rust; ưu tiên nhẹ, nhanh và
bảo mật. Lấy Obscura làm baseline có pin phiên bản, rồi mở rộng Firefox/Chrome.
Bảo toàn source/interpreter nghiên cứu và owner changes. Sau mỗi run ghi kết
quả rồi dọn generated output, chỉ giữ build/report mới nhất cần thiết.

## CSS selector trên trang Web APIs của MDN

Rook lưu trạng thái khớp của mỗi nút bằng bitset và dùng chỉ mục để bỏ qua các
chuỗi selector chắc chắn không khớp. Trần công việc của stylesheet vẫn là 4
triệu, gồm chi phí duyệt DOM, kiểm tra selector và khởi tạo bitset.
Trên bản HTML/CSS ghi nhận từ MDN, bộ đếm dừng ở 4.002.121 với bản trước và bản
mới xử lý xong ở 1.270.401 dù xét thêm 20 selector. Fixture với các selector
khớp rộng vẫn kích hoạt trần công việc.

Qua MCP, Rook tải trang Web APIs bằng HTTPS, đọc 1.729 nút qua bốn trang
snapshot và bấm liên kết sang tài liệu `XMLHttpRequest`. Ca này tắt script
trang. Ca CSP riêng bật script và kiểm tra thiết lập giao diện qua lần tải lại.
Rook, Chrome và Firefox trả cùng giá trị CSS trên fixture 7.000 phần tử và 500
quy tắc. Rook cũ vượt giới hạn xử lý và Obscura v0.2.9 trả giá trị khác. Fixture
100 quy tắc chạy đúng ở cả hai bản Rook, với p50 trong khoảng 5,62-5,74 ms và
chưa cho thấy bản mới nhanh hơn. Hồ sơ đo lưu tại `reports/selector-work/`.

Trên bài riêng gồm năm redirect HTTP/1.1 và cùng DOM đích, Rook và Obscura
đều đạt 86/86 tác vụ ở từng lượt và từng mức trễ. Ở mức không thêm trễ, p50 là
3,01-3,11 ms trên Rook và 4,41-4,65 ms trên Obscura. RAM đỉnh lấy mẫu toàn cây
tiến trình là 27,42-27,47 MiB trên Rook và 24,67-25,02 MiB trên Obscura.

## CSS tác giả trên MDN

Broker đọc CSP từ phản hồi điều hướng cuối, kiểm tra từng URL CSS trước khi
tải, kể cả `@import` và redirect. JavaScript, Fetch và ảnh vẫn dùng quyền
hiện có của từng loại tài nguyên. Trang MDN thật đã trả về giá trị CSS tác
giả cho AI qua `getComputedStyle`, gồm màu, padding, font khai báo và
`display: grid`. [Phạm vi CSS và CSP](STYLESHEETS.md#response-content-security-policy).

## Định hình chữ OpenType khi dựng layout

Lõi Rust đưa thiết lập OpenType từ CSS xuống bộ định hình chữ dùng chung cho
đo chiều rộng, ngắt dòng và vẽ glyph. Fixture cùng font đối chiếu kerning,
ligature và chiều rộng chữ số với Chrome. MDN thật đã qua lỗi
`font-feature-settings: "calt" 0`. Checkpoint OpenType dừng ở `display: grid` khi xuất PNG.
[Phạm vi định hình chữ](FONTS.md#opentype-features-in-layout).

## CSS Grid trong layout Rust

Rook đã dựng các cột và hàng Grid, gồm `fr`, `minmax()`, vùng có tên, phần
tử gộp ô, tự động xếp ô và phần tử con qua `display: contents`. Fixture cùng
tác vụ kiểm tra tọa độ, điểm ảnh và hit test với Chrome và Firefox. AI dùng
điểm ảnh PNG để bấm vào vùng Grid. Trên trang MDN thật, lỗi `display: grid`
đã qua. Bước xuất PNG dừng khi gặp phần tử Grid định vị ngoài luồng.
[Phạm vi CSS Grid](LAYOUT.md#css-grid-layout).

## Định vị ngoài luồng trong layout Rust

Hộp `absolute` dùng containing block đã dựng xong, kể cả vùng Grid có chỉ
định đường lưới. Hộp `fixed` giữ tọa độ viewport khi cuộn. PNG và hit test
dùng chung thứ tự lớp vẽ. MDN thật đã qua menu trợ năng định vị tuyệt đối.
Bước xuất PNG dừng ở phần viền hoặc khoảng đệm của phần tử inline.
[Phạm vi định vị và lớp vẽ](LAYOUT.md#positioned-layout-and-paint).

## Ảnh PNG trang MDN qua API AI ở checkpoint trước

Rook dựng marker danh sách từ HTML và CSS, gồm dấu đầu dòng và số thứ tự.
AI mở trang MDN qua HTTPS, cuộn tới ô bảng, chờ observer rồi lấy ảnh PNG
do bộ vẽ Rust tạo. Fixture danh sách đối chiếu hộp layout, CSS và vùng nét
marker với Chrome, Firefox, đồng thời click vào marker bằng MCP.
[Phạm vi danh sách HTML](LAYOUT.md#html-list-markers).

## Layout lần đầu trên MDN

Rook dùng độ tiến của chữ đã qua định hình để tính ngắt dòng và lưu kết quả
cho cả đoạn liền kiểu trong lần dựng layout. Các nét đứt SVG dùng chung
đường bao cho ảnh PNG và điểm click. Phép thử mở trang MDN thật, đọc ô bảng,
lấy tọa độ, cuộn qua MCP và quan sát ô đi vào viewport.
[Layout chữ](LAYOUT.md), [Nét đứt SVG](VECTORS.md#local-gradients-clip-paths-and-masks).

## Gradient, clip path và mask trong SVG

Lõi Rust vẽ gradient tuyến tính cho fill và stroke, áp dụng clip path khi xác
định điểm click và dùng alpha hoặc luminance để ghép mask. Fixture HTTP kiểm
tra ảnh PNG và điểm hit với Chrome, Firefox, rồi click hình đã clip qua MCP.
[Phạm vi và giới hạn SVG](VECTORS.md#local-gradients-clip-paths-and-masks).

## Layout bảng HTML

Lõi Rust chia hàng, cột và ô gộp, tính kích thước bảng tự động hoặc cố định
và cập nhật hình học khi đổi span. AI dùng cùng layout để cuộn tới một ô,
đợi observer rồi click nút theo tọa độ ảnh PNG. [Phạm vi layout bảng](LAYOUT.md#html-table-layout).

## Iframe và phiên AI

Rook tính kích thước nội dung, padding và viền của iframe qua CSS. Vùng
cuộn, observer, hit test và PNG dùng chung hình học phía trang cha. AI có
thể mở iframe từ ref, bấm link, gửi form trong phạm vi hỗ trợ và chuyển qua
lại giữa các tài liệu con trong một worker riêng. Ảnh PNG trang cha hiển thị
iframe đã tải và nhận cú bấm vào đúng phiên con. Viewport con tự theo kích
thước khung khi AI thao tác hoặc chụp ảnh. Phiên AI tự tải iframe đủ điều kiện
và tải iframe lazy khi khung vào vùng nhìn thấy. Thứ tự sự kiện tải và DOM
giữa các frame còn đang phát triển.
[Phạm vi phiên iframe](IFRAME-SESSIONS.md).

## Layout khi phần tử inline chứa block

Lõi Rust chia các đoạn inline quanh phần tử block và dùng cùng thuật toán
tính kích thước nội tại, canh dòng và gộp lề của block cha. AI dùng ảnh PNG
native và điểm click để thao tác trên block, giữ đúng phần tử trong DOM.
[Phạm vi layout và khác biệt CSSOM](LAYOUT.md).

## IntersectionObserver theo layout và scroll native

Observer theo dõi viewport và vùng cuộn lồng nhau, dùng vùng clip của layout
Rust và trả callback bất đồng bộ khi đổi trạng thái hoặc qua ngưỡng. Fixture
AI cuộn tới mục tiêu, chờ ảnh tải qua HTTP và click nút vừa được bật.
[Phạm vi geometry và quota](INTERSECTION-OBSERVER.md).

## Animation frame cho trang web động

Worker lên lịch requestAnimationFrame bằng Rust. Callback trong một khung
dùng chung timestamp và chạy theo thứ tự đăng ký. AI có thể chờ selector
được cập nhật từ callback, lấy ref mới rồi click và đọc DOM sau khung kế tiếp.
[Phạm vi đồng hồ và phép thử](ANIMATION-FRAMES.md).

## Giảm một luồng broker cho mỗi phiên

Luồng giám sát tài nguyên đọc stderr của worker giữa các lần lấy mẫu. Trần
8 KiB tính trên toàn vòng đời worker. Broker thu hồi worker vượt trần ngay
cả khi bộ đọc stdout đang chờ một frame chưa hoàn chỉnh.
[Đường đọc và phép thử](PROCESS-RESOURCES.md#managed-worker-diagnostic-pipe).

## Trần RSS gộp theo broker

Các worker của cùng broker chia sẻ trần RSS mẫu 512 MiB. Mỗi worker vẫn có
trần 256 MiB. Broker thu hồi worker có mẫu vượt trần gộp và hủy quyền tài
liệu của phiên đó. Phép thử native kiểm tra việc thu hồi khi client rảnh,
giữ phiên khác hoạt động và dùng lại ngân sách sau khi thu hồi.
[Chính sách và phép thử](PROCESS-RESOURCES.md#aggregate-worker-rss-per-broker).

## Fuzzing HTML/DOM và IPC worker

Hai harness chạy AddressSanitizer và LeakSanitizer trên HTML/DOM native và
bộ nhận dữ liệu worker. Chúng kiểm tra liên kết DOM, snapshot, fragment,
khôi phục tài liệu qua các khối UTF-8 và từ chối transfer thiếu khối.
Kết quả chỉ áp dụng cho các thư viện Rust đã chạy. Fuzz dài hạn, V8 và sandbox
của hệ điều hành còn cần kiểm tra riêng. [Cách build, chạy và đọc kết quả](NATIVE-FUZZ.md).

## Cập nhật preview xác thực qua HTTPS

Updater TUF dùng root và digest cấp riêng, xác minh ZIP cùng code seal rồi
chuyển `current` nguyên tử sang phiên bản mới. Harness qua HTTPS cục bộ chạy
cặp binary sau nâng cấp, kiểm tra phát lại, hạ phiên bản, metadata hết hạn,
chữ ký sai, đổi root và phục hồi sau gián đoạn trước kích hoạt. Kho cập nhật
và khóa phát hành chính thức vẫn mở. [Cách tạo kho và chạy updater](PREVIEW-UPDATES.md).

## Gói preview macOS Apple Silicon

Tool đóng gói ghim cặp broker/worker strict theo báo cáo kiểm tra, ký lần lượt
worker và bundle bằng Hardened Runtime rồi thử `sandbox-check` từ ZIP đã giải
nén. Chỉ worker nhận entitlement JIT. Preview có chữ ký ad-hoc. Các mốc
Developer ID, notarization, bộ notice đầy đủ và kho cập nhật chính thức vẫn mở.
[Cách đóng gói và kiểm tra](MACOS-PREVIEW.md).

## Một watchdog cho các tài liệu liên tiếp trong worker

Worker khởi động luồng watchdog khi tạo realm đầu tiên. Mỗi tác vụ đăng ký
deadline và handle của isolate đang chạy. Hoàn thành, hủy hoặc hết hạn đều
thu hồi handle dưới cùng mutex. Worker tiếp tục tạo isolate, DOM và quyền
truy cập riêng cho mỗi tài liệu. Giới hạn 250 ms cho tác vụ V8 vẫn áp dụng.

## Broker đọc trực tiếp READY từ pipe trên macOS

Luồng khởi động chờ pipe với deadline ba giây và đọc đúng số byte của READY.
Sau khi chốt accounting và xác nhận cho worker, broker chuyển stdout cho
luồng nhận kết quả. Luồng này đọc tiếp phần dữ liệu còn trong pipe. Handshake
lỗi vẫn thu hồi tiến trình do broker quản lý ở cả CLI một lần và phiên MCP.

## HTTP chạy trên luồng broker đã sở hữu

Broker chạy một runtime Tokio trên luồng gọi cho mỗi lần tải, gồm preflight,
redirect và đọc body. Mỗi chặng vẫn tạo client riêng theo DNS đã kiểm tra, xác
minh địa chỉ kết nối và dùng Rustls với gốc tin cậy Mozilla. Trần body áp dụng
trên từng khối đã giải nén. Deadline áp dụng cho cả quá trình nhận phản hồi,
kể cả khi server gửi đều từng phần nhỏ.

## Quota chung cho bộ đệm và bộ nhớ WebAssembly

Bản V8 sandbox nghiêm ngặt dùng chung ngân sách 64 MiB mỗi isolate cho buffer
cố định, buffer co giãn, buffer chia sẻ tăng kích thước và bộ nhớ tuyến tính
WebAssembly. V8 tính theo trang có quyền truy cập và trừ quota trước khi mở
quyền truy cập. Thu nhỏ một buffer trả lại phần quota của các trang bị đóng.
Một vùng dữ liệu được chia sẻ chỉ giữ một khoản quota của isolate đã cấp phát.
Broker tiếp tục đo RSS, footprint và CPU của toàn worker. Xem [phạm vi và
kiểm tra](PROCESS-RESOURCES.md#v8-backing-store-allowance).

## Ngân sách bộ đệm V8 theo isolate

Mỗi isolate có tối đa 64 MiB cho tổng vùng dữ liệu còn sống của ArrayBuffer
kích thước cố định, SharedArrayBuffer kích thước cố định và typed array dùng
bộ nhớ ngoài heap. Bộ cấp phát gốc của V8 vẫn đặt dữ liệu trong heap sandbox
của bản nghiêm ngặt. Tác vụ vượt quota nhận `RangeError`; V8 trả lại ngân sách
khi giải phóng vùng dữ liệu. `ArrayBuffer` co giãn và `SharedArrayBuffer` tăng
kích thước có trần 64 MiB trên từng đối tượng. Tổng bộ nhớ của chúng và bộ nhớ
tuyến tính WebAssembly tiếp tục được broker giám sát qua RSS và footprint.

Kiểm tra qua broker trên macOS arm64 bao gồm cấp phát đúng ngưỡng, giữ nguyên
dữ liệu sau khi từ chối, tái sử dụng quota sau khi giải phóng, cách ly phiên,
và tạo quota mới khi điều hướng. Các kiểm tra idle tiếp tục xác nhận worker
bị thu hồi khi vượt ngân sách tài nguyên của tiến trình. Xem [kiểm tra và
phạm vi áp dụng](PROCESS-RESOURCES.md#v8-backing-store-allowance).

## Tạo isolate trong lúc chờ tài liệu

Sau khi broker xác nhận quyền sở hữu worker và chốt accounting khởi động,
lệnh xác nhận riêng có thể yêu cầu tạo một isolate mới nếu fetch còn chạy.
Isolate này chỉ dành cho lệnh Load đầu tiên. Context, DOM, storage, URL và
quyền tài nguyên được gắn khi Load hợp lệ đến. Reset bỏ isolate chờ. Các
lượt điều hướng sau tiếp tục tạo isolate riêng.

Hai lượt A/B trên cùng trang inline DOM với heap sandbox nghiêm ngặt đạt
1.020/1.020 đầu ra đúng. Ở độ trễ phản hồi 25 ms, p50 giảm 1,19 và 2,10 ms.
Ở 100 ms, p50 giảm 2,03 và 3,39 ms. p95 thấp hơn cả hai lượt ở hai mức trễ
này. Ở 0 ms, p50 chênh dưới 0,1 ms và kết quả RSS dao động theo lượt đo.
Trace riêng ghi nhận cả 30 isolate hoàn tất trước khi fetch kết thúc ở
fixture 30 ms. Cả 60 lượt phản hồi ngay tạo isolate sau khi vào đường Load.

## Bản thử V8 heap sandbox nghiêm ngặt trên macOS arm64

`sh scripts/build.sh --heap-sandbox` dựng V8 158.1.0 từ các revision đã ghim
và link cùng Rust bindings sinh từ bản build đó. Khởi tạo PartitionAlloc
trước V8 để vùng địa chỉ thấp được bảo vệ. V8 yêu cầu đầy đủ vùng địa chỉ
riêng và kiểm tra chế độ sandbox thực tế trước khi worker chạy JavaScript.
`rook sandbox-check` xác nhận cờ trong tiến trình chịu sandbox macOS.

Bản thử qua 23 kiểm tra runtime, gồm WebAssembly, và 45 kiểm tra CSP, gồm
trang Web APIs của MDN qua MCP và bộ fixture chung với Chrome, Firefox và
Obscura. Hard CPU/RSS và giới hạn tài nguyên toàn browser vẫn là các gate
riêng. Xem [cách build và kiểm tra](JS-ENGINE.vi.md#bản-build-có-v8-heap-sandbox-trên-macos-arm64).

## Bản thử CSP cho script inline có SHA-256

Broker áp dụng policy của phản hồi HTML cuối cùng. Rook dùng SHA-256 trong
`script-src-elem`, `script-src` hoặc `default-src` và yêu cầu hash có trong
mọi header CSP thực thi. Worker chỉ cấp quyền cho script inline cổ điển
do parser đọc. Meta CSP thu hồi quyền cho script tiếp theo. Script tải ngoài,
module, handler inline, `eval`, `Function`, WASM và tải tài nguyên phụ vẫn bị
chặn theo policy bảo thủ hiện tại. Xem [phạm vi CSP](RESOURCE-LOADING.md#content-security-policy).

MCP mở trang Web APIs của MDN qua HTTPS, lưu `theme=dark` trong phiên cách ly
và tải lại. Script được header CSP cho phép đọc cấu hình và cập nhật DOM thành
`data-theme="dark"`. Bản arena trước giữ `data-theme="light dark"` dù đã lưu
cùng giá trị. Rook, Chrome 159 và Firefox 162 cùng đúng cả 9 fixture CSP chung.
Obscura 0.2.9 đúng một fixture, ca chỉ có report-only. Tám fixture có policy
thực thi không đủ điều kiện so tốc độ dựa trên đầu ra.

Benchmark cold cho Rook 945/945 và Obscura 560/945 đầu ra đúng. Trên 16 tác
vụ chung, Rook dùng ít RSS mẫu hơn cả 16 và Obscura có p50, p95 và CPU thấp
hơn cả 16. Benchmark phiên đã mở cho Rook 1.360/1.360 và Obscura 510/1.360 đầu
ra đúng. Rook có p50, p95, CPU và RSS mẫu thấp hơn và throughput tuần tự cao
hơn trên cả sáu profile đủ điều kiện so sánh.
Smoke Rook, Chrome và Firefox đạt 405/405 đầu ra, với 81 profile đóng sạch.

## Bản thử arena DOM 16.384 node

Arena cấp slot theo nhu cầu. Trên arm64 macOS, kích thước `Node` giảm từ
304 xuống 256 byte vì dữ liệu doctype và processing instruction được cấp
phát riêng khi có node tương ứng. Phần cấp phát riêng được tính vào quota.
Trần dữ liệu DOM là 4 MiB. Bộ xử lý cây có tối đa 8 Mi đơn vị công việc,
theo tỷ lệ 512 đơn vị trên mỗi slot arena tối đa. Những giới hạn này tách
riêng với độ sâu 128, thời gian thực thi và số đối tượng dataset.

Rook mở được bài HTML và Go trên Wikipedia với cấu hình phiên mặc định.
Bài HTML trả 5.181 phần tử ngữ nghĩa qua 11 phần snapshot và ref có ID cao
nhất là 15.497. AI dùng ref 15.296 để mở bài About Wikipedia qua HTTPS.
Bài Go trả 5.397 phần tử qua 11 phần và có ref tới ID 13.249. Hai trang
đều gửi CSP khiến Rook chặn script theo chính sách hiện tại.

Trên fixture 12.288 node, Rook, Obscura, Chrome và Firefox trả cùng kết quả
đếm node, đọc giá trị input và đọc dataset. Bản Rook trước trả lỗi trần
node trên fixture này và hai bài Wikipedia. Fixture sức chứa còn xác nhận
AI fill ở node 16.383, lỗi vượt trần node, lỗi vượt hạn mức xử lý cây với
ít node và khả năng mở tài liệu mới để phục hồi.

Trong lượt đo AI fill và dataset ở 8.192 node, RSS mẫu toàn cây process
của bản trước là 27,73 MiB và của bản mới là 26,64 MiB. Ở 16.384 node,
bản mới đạt p50 10,54 ms, p95 10,76 ms và RSS mẫu 31,86 MiB.
Lượt đo này dùng 85 workflow đúng cho mỗi cấu hình và phân riêng thời
gian, CPU, RSS và throughput.

Bộ benchmark warm với Obscura cho Rook 1.360/1.360 đầu ra đúng. Rook có
p50, p95, CPU và throughput tốt hơn trên cả sáu profile chung đủ điều kiện,
và RSS mẫu thấp hơn ở năm profile. Obscura có p50 cold thấp hơn trên cả
16 tác vụ chung. Smoke trên Rook, Chrome và Firefox đạt 405/405 đầu ra
đúng, với 81 profile đóng sạch.

## Bản thử tối ưu đường gửi IPC

Writer báo ngay khi hàng đợi có chỗ, khi trả lượt gửi bulk hoặc khi đóng
receiver. Mỗi phiên có tám lượt bulk và một deadline cho mỗi lần gửi.
Resource đang chờ tiếp tục kiểm tra permit bị thu hồi. Broker chuyển quyền
sở hữu buffer HTML vào lệnh Load và buffer script vào lệnh Resume, giảm số
lần cấp phát và sao chép trước khi đóng frame.

Trace trước thay đổi trên fixture nhỏ ghi nhận khoảng 8,8 đến 9,2 ms từ
lúc gọi launcher đến khi worker vào `main`. Khoảng này gồm sandbox, loader
và scheduling. Tối ưu hiện tại tập trung vào phần IPC sau khi worker qua
bước xác nhận native accounting.

Hai lượt đo cold có cùng đầu ra trên bốn cỡ tài liệu. Ở 256 KiB, p95 bản
trước là 20,89 và 20,20 ms, còn bản mới là 19,72 và 19,47 ms. Ở 1 MiB, p50
bản trước là 24,14 và 24,96 ms, còn bản mới là 24,54 và 24,56 ms.
Obscura đạt p50 21,91 và 22,13 ms ở 1 MiB. Các fixture đệm bằng comment chứa
nhiều dấu ngoặc kép để đo cả chi phí escape qua IPC.

Bộ cold CLI 27 tác vụ đạt 945/945 đầu ra đúng ở Rook và 560/945 ở
Obscura. Trong 16 tác vụ cùng đủ điều kiện, Obscura có p50, p95 và CPU
thấp hơn cả 16. Rook có RSS mẫu thấp hơn cả 16. Warm cho Rook 1.360/1.360
và Obscura 510/1.360 đầu ra đúng. Rook có p50, p95, CPU và RSS mẫu thấp
hơn và throughput tuần tự cao hơn trên cả sáu profile warm đủ điều kiện.
Smoke đạt 405/405 đầu ra trên Rook, Chrome và Firefox với 81 profile đóng sạch.

Bộ kiểm thử HTTP và charset dùng trần 1 MiB từ manifest cho các ca tải quá
cỡ, gzip và mở rộng UTF-8. Test native kiểm lần lượt việc trả lượt bulk, mở
chỗ trống trong hàng đợi, đóng receiver và thu hồi permit khi đang chờ.

## Bản thử tải tài liệu mạng 1 MiB

Broker kiểm ba giới hạn độc lập ở đầu vào đã giải nén, UTF-8 đã giải mã và
HTML đã chuẩn hóa. Worker nhận tài liệu lớn theo khối 32 KiB có request ID,
generation và offset, rồi mới chạy parser và V8. API `load` dùng giới hạn
256 KiB. Trần DOM riêng là 8.192 node và đã chặn một số bài Wikipedia lớn
trong probe.

Native MCP và CLI tải đủ tài liệu fixture 1.048.576 byte, giữ charset,
cookie và storage đúng scope, chạy script ở cuối trang một lần. Fixture
POST theo redirect 307 nhận được cùng tài liệu lớn. Các ca vượt trần byte,
gzip, charset, HTML chuẩn hóa và phản hồi thiếu byte đều bị từ chối và
phiên mở lại được tài liệu hợp lệ sau mỗi ca.

Với page scripting tắt, MDN Web APIs và bài Zig trên Wikipedia đều trả HTTP
200. Rook đọc 1.729 phần tử snapshot trên MDN qua bốn lát cắt, rồi theo ref
đến bài XMLHttpRequest.

Hai lượt cold trên bốn fixture từ 64 KiB đến 1 MiB đều cho Rook và Obscura
140/140 đầu ra đúng mỗi lượt. Bản Rook trước đó lỗi frame worker ở fixture
256 KiB và lỗi trần tài liệu ở 512 KiB và 1 MiB. Với fixture 1 MiB, p50 Rook
lần lượt là 23,51 và 25,38 ms, còn Obscura là 21,62 và 22,39 ms. Rook có
RSS mẫu thấp hơn ở cả hai lượt đó. Trên sáu profile warm cùng đủ điều kiện,
Rook có p50, p95, CPU và RSS mẫu thấp hơn và throughput tuần tự cao hơn.

Chạy lại từ root của repo với cặp binary cùng thư mục.

```sh
sh scripts/build.sh
python3 scripts/check_document_ingress.py target/release/rook --live --output target/document-ingress.json
```

## Bản thử phân trang snapshot sau 0.61

Broker MCP và NDJSON nhận `next_cursor` để đọc tiếp các phần tử theo thứ tự
DOM. Mỗi lát cắt tối đa 512 phần tử và có hạn mức byte riêng. Cursor và ref
hết hạn theo phiên, document, revision và epoch. Thay đổi từ timer cũng được
worker phát hiện, và AI có thể lấy snapshot mới khi cursor cũ bị từ chối.

Fixture đọc được 1.102 phần tử qua ba lát cắt, bấm phần tử ở lát cắt cuối và
kiểm tra con trỏ dùng lại, khác phiên, đổi trang hoặc DOM thay đổi. Hai trang
MDN chạy với page scripting tắt có HTTP 200 và lần lượt 740, 545 phần tử đủ
điều kiện. Rook bấm được liên kết `<wbr>` bằng ref ở lát cắt sau. Roadmap tiếp tục với tài liệu vượt
256 KiB, tương thích CSS/JavaScript và các gate production.
Giao thức và lệnh tái hiện ở [AI-PROTOCOL.md](AI-PROTOCOL.md).

Lượt đo của bản thử giữ nguyên hợp đồng tác vụ. Obscura v0.2.9 so với Rook
đạt 510/1.360 và 1.360/1.360 lượt warm đúng. Trong sáu profile chung đủ điều
kiện, Rook có p50, p95, CPU và RSS mẫu thấp hơn và throughput tuần tự cao
hơn cả sáu. Cold CLI đạt 945/945 lượt đúng ở Rook và 560/945 ở Obscura. Trên
16 tác vụ cold có đầu ra đúng ở hai bên, Obscura có p50/p95 và CPU thấp hơn
cả 16, còn Rook có RSS mẫu thấp hơn cả 16. Smoke trên 27 tác vụ đạt
135/135 đầu ra ở mỗi engine Rook, Chrome và Firefox, với 81 profile đóng
sạch. Kết quả smoke chỉ dùng để kiểm tra đầu ra. Bản thử được giữ riêng
để tiếp tục các gate phát hành.


## Checkpoint hiện tại 0.61

Native `Node.cloneNode`, document owner và template/adoption đã qua59 ca trên mỗi
engine,36 kiểm tra cách ly,4 quota và512 mẫu HTML lỗi. AI fill/click form đã clone
và POST thật trên fixture. Bốn luồng tài liệu HTTPS pass; Python Introduction có
4189 node và không còn lỗi thiếu cloneNode. Xem [CLONING.md](CLONING.md).

Probe native tái hiện CPU counter giảm qua exec. Worker chỉ nhận dữ liệu sau khi
broker chốt accounting; CPU đã quan sát không được hoàn lại, và mức giảm sau
xác nhận vẫn bị chặn. Fetch song song với khởi động đã được khôi phục. A/B p50 tại
25ms header delay:41,777ms ở0.60 và41,689ms ở0.61; hai cấu hình còn lại chênh dưới
1ms trong lượt đo. Xem [PROCESS-RESOURCES.md](PROCESS-RESOURCES.md).

Bộ đo đầu bị từ chối vì9 Chrome exit2 dù output đúng, và được lưu nguyên trong
archive chẩn đoán. Bộ cuối xác nhận đóng54 context Chrome,13.770/13.770 output
đúng và162 browser/profile đóng sạch. Giữ26 tác vụ/42 HTTP pins cũ, thêm clone
thành27/43. Rook thắng p50/p95/RSS/throughput27/27 và CPU25/25 tác vụ đủ dữ liệu
so với cả hai engine trong hợp đồng này. Hai lượt warm Obscura:6/6 p50/p95/CPU/
throughput,5/6 RSS; cold p50 chỉ tốt hơn1/16. Không suy ra thắng toàn browser.

353 Rust tests,176 lệnh chức năng,760 input cố định,129 report cộng validation,
9 visual và4 embedded slice. Dọn10.748 file/3.964.910.951 byte logic;60 gate sau
dọn và188 Python AST pass. Artifact giữ đúng hash đã đo. Goal vẫn active: layout
trang thật, snapshot dài, tail latency, desktop, hard quota, V8 heap sandbox,
sustained fuzz/audit và signing/update vẫn mở.

## Checkpoint trước 0.60

Thêm native dataset/DOMStringMap và mở arena DOM có giới hạn từ4096 lên8192.
Giữ độc lập body256KiB/4096 variadic arguments và authority broker. Corpus61 ca
ba engine ghi rõ khác biệt cài đặt và hạn chế lone UTF16 surrogate của Rook.
27 gate authority/quota cùng2048 tên,9 gate capacity/recovery và ba profile đo
CPU/RAM/throughput kiểm phần mở rộng. Thêm tác vụ dataset chung, bảo toàn25
biểu thức/41 HTTP pins cũ. Xem [DATASET.md](DATASET.md) và validation hiện tại.

Dataset cho script switcher Python chạy tiếp, tạo thêm222 node hợp lệ. Đây là
tăng sức chứa có chi phí cần đo, chưa phải browser parity hoặc lợi thế bảo mật.
CloneNode đã được bổ sung ở0.61; snapshot trang dài và full web compatibility vẫn mở.

## Checkpoint trước 0.59

Sửa lỗi báo realm hỏng khi finite Wait hết lượt2 giây mà parser còn chờ CSS.
Report được phép trả trạng thái document chưa hoàn tất; Execute vẫn bị từ chối
trong lúc loading. Parser tiếp tục bằng đúng typed reply, script không chạy lại.
Giữ nguyên budget tải tích lũy12 giây, quota, sandbox và guard CPU/RAM.
Xem [LOADING-WAIT.md](LOADING-WAIT.md).

Bốn ca Chrome/Rook kiểm CSS head/body/404 chậm và TLA chờ marker riêng;
năm gate kiểm HTTP receipt không lặp, ref cũ, session khác, deadline và phục hồi.
Đọc HTTPS Rust Learn, Python Tutorial, click Introduction bằng ref native và
GNU GPLv3 đạt bốn workflow. Cảnh báo script/CSS/ảnh/layout được giữ; chưa full
site compatibility. MDN vượt512 snapshot elements, Wikipedia vượt body quota,
CERN HTTPS lỗi transport trong khám phá. Probe ở0.59 xác nhận dataset/cloneNode
chưa có; dataset được bổ sung trong0.60; đây là các đầu việc tiếp theo cùng snapshot trang dài có giới hạn.

Vòng chức năng đầu dừng ở History: Rook50/50, Firefox50/50, Chrome49/50;
150 browser/profile vẫn đóng sạch. Lỗi xảy ra ở focus readiness trước chạy ca.
Helper nay chờ actual focus tối đa1 giây với CDP budget còn lại, không emulate
focus/retry page action.23 gate gồm negative/transport/cleanup và16 context thật.
Grace đóng tự nhiên của helper từ5 thành15 giây, vẫn buộc exit0/profile removal;
log thêm pre-group exit/timeout/final exit. Các lượt stress từng đóng không sạch,
gồm một mã-9, vẫn chưa có nguyên nhân chắc chắn. Một lượt sau đóng tự nhiên
2,677 giây, dưới grace cũ, nên không chứng minh grace mới đã sửa nguyên nhân.
Giữ toàn bộ failure/journal/source và chẩn đoán cũ0.58 trong validation.

Vòng source cuối:741 input,329 Rust tests,167 lệnh chức năng
(103 core/53 oracles/7 references/4 live), Clippy cả hai cấu hình đều qua;
không failure/retry ở vòng cuối hay các lệnh qualifying measurement.
Warm hai lượt: Rook2720 output đúng, Obscura1020; sáu profile chung có p50/p95/
CPU/RSS thấp hơn6/6 cả hai lượt, throughput5/6. fetch-fragment có throughput
lượt1 R19,342/O19,449 workflow/s; lượt2 R21,523/O20,245. Cold Rook875/875,
Obscura525/875;15 tác vụ chung, p50 thấp hơn1/15 ở lượt này (dynamic-inline-ordered,
17,558/17,690ms). Chênh lệch nhỏ này chưa chứng minh cold win ổn định.

Hai lượt Chrome/Firefox:12.750/12.750 workflow đúng,150 browser/profile đóng sạch.
Giữ25 tác vụ/41 HTTP body pins. p50/p95/RSS/throughput tốt hơn25/25 cả hai lượt
so với cả hai; CPU23/23 đủ coverage. Đây là hợp đồng navigation/evaluate headless,
không phải full rendering/security/browser parity hoặc đo tách riêng tác động fix.

Giữ đúng pair đã đo,122 evidence JSON cộng validation,9 visual và4 embedded
slices1.163.128 byte kiểm hash sau cleanup.57 kiểm sau cleanup/179 Python AST
qua; dọn3.495.222.561 byte logic/9.156 file generated, không xóa unknown path;
target không còn và owned runtime0. Bản guard0.58 ba file77.790.474 byte chỉ xóa
sau kiểm hash toàn bộ artifact/report/source/slices; source/research được giữ.
Goal vẫn active: mở rộng DOM/site coverage, điều tra các lỗi lịch sử chưa rõ,
hard native/global quotas, heap sandbox, sustained fuzz/audit và desktop/signing/
updates vẫn bắt buộc. Không đánh dấu R5/R7/R8 hoặc full goal complete.

## Checkpoint đã chốt 0.58

Worker dùng native timer hữu hạn giảm coalescing khi broker đang chờ selector
hoặc hoàn tất navigation. Bounded Rust FIFO vẫn giữ data/backpressure; một kernel
queue với hai event ID, không thêm thread, IO grant hay QoS/global setting. Khóa
chung giữa activation, queue check và quyết định notify làm rõ quan hệ đồng bộ;
không giữ khóa khi enqueue có thể block hoặc khi chờ trong kernel. Background giữ
đường blocking cũ. Xem [PRECISE-WAIT.md](PRECISE-WAIT.md).

14 Rust gates,21 giá trị ABI public SDK và6 ca HTTP/AI kiểm timer, Fetch wake,
stale refs,128 lượt chờ giữ4 descriptor/worker, timeout recovery và session riêng.
Parent guard30s CPU/256MiB/10ms và sandbox trước exec vẫn giữ nguyên. Một crate
Rust local không thêm dependency registry; scope unsafe mới chỉ gồm owned queue/
FD flags/kevent64. Energy, release backends, hard native/global quotas và audit
vẫn chưa đạt; đây chưa là production isolation.

737 input đóng băng,329 Rust tests,163 lệnh chức năng, Clippy cả hai cấu hình
và56 kiểm tra sau cleanup đã qua. Hai lượt warm có5440 workflow được đo;
Rook2720 và Obscura1020 output đúng. Trên6 profile chung đủ eligibility, Rook
p50/p95/CPU/throughput tốt hơn cả hai lượt ở6/6; RSS5/6. keyboard-timer có RSS
24,03125/24,1875MiB ở lượt1 (R/O), lượt2 cùng24,125MiB. Không suy ra RAM win6/6.

Cold: Rook875/875, Obscura525/875;15 tác vụ chung, Rook p50 tốt hơn0/15.
Hai lượt Chrome/Firefox:12.750/12.750 workflow đúng,150 browser/profile đóng sạch,
giữ25 task/41 body pins. p50/p95/RSS/throughput tốt hơn25/25 cả hai lượt, CPU23/23
đủ coverage. Chỉ kết luận theo hợp đồng headless này; chưa có browser/render/
security parity hoặc thắng browser tổng thể.

Đã sửa helper Chrome dereference root null bằng điều kiện ready có kiểm root;
ca Chrome root-less thật trả false,141 kỳ vọng resource encoding giữ nguyên.
Một mismatch startup cũ chưa giữ được response gốc nên vẫn chưa có nguyên nhân;
2160 lượt tái hiện sau đó đúng không chứng minh đã sửa. Năm Chrome dump-dom exit2
vẫn giữ là failure dù DOM đúng; subset tái hiện sau đóng sạch. Có logger lưu đầy
đủ response/stderr/source/pair nếu mismatch tái diễn. Các failure, source cũ và
lượt chức năng bị thay thế đều nằm trong validation; không nới gate hoặc chọn
lại mẫu benchmark để tạo win. Những vấn đề này vẫn là diagnostic/release concern.

Giữ đúng pair đã đo,119 evidence JSON cộng validation,9 visual và4 embedded slices
đã kiểm hash sau cleanup. Dọn3.491.121.552 byte logic/9.209 file output sinh lại
được; không có path chưa nhận diện bị xóa, target không còn và không còn runtime
sở hữu. Source/interpreter nghiên cứu được giữ. Goal vẫn active; tiếp theo mở
corpus website thật/compatibility và tiếp tục điều tra lỗi tái diễn, hard quotas,
heap sandbox, sustained fuzz/audit cùng các gate desktop/signing/updates.
Không đánh dấu R5/R7/R8 hoặc full goal complete từ checkpoint này.

## Checkpoint đã chốt 0.57

Broker giám sát CPU/RSS/đỉnh task footprint quan sát được của từng worker, kể cả
khi AI không gửi lệnh. Ngưỡng cố định30 giây CPU toàn vòng đời/256MiB/10ms;
Reset/Load không xóa CPU đã dùng. Vượt ngưỡng hoặc mất accounting sẽ kill/reap,
thu hồi quyền cookie/storage/resource và từ chối Load mới. Khóa chung giữa cấp
quyền và retirement ngăn phục hồi quyền sau thu hồi. Giữ nguyên sandbox trước
exec; không thêm dependency registry. Xem [PROCESS-RESOURCES.md](PROCESS-RESOURCES.md).

Có hai lời gọi OS chỉ đọc trong module unsafe riêng, public-SDK ABI được kiểm
bằng C độc lập; native fork dưới policy hiện tại phải bị từ chối. Ba ca native
thực kiểm CPU idle qua Reset/Load, RAM idle và one-shot. Trang HTTP thật tăng
ArrayBuffer lúc client rảnh bị dừng; session khác giữ state, ref cũ và navigation
mới không thực hiện IO. Đây là sampled enforcement, chưa phải atomic hard RSS,
quota broker/toàn browser hoặc production isolation.

730 input đóng băng,315 Rust tests,160 lệnh chức năng, Clippy cả hai cấu hình
và54 kiểm tra sau cleanup đã qua. Hai lượt Chrome/Firefox có12.750/12.750 workflow
đúng và150 browser/profile đóng sạch. Giữ25 task/41 HTTP body pins; p50/p95/RSS/
throughput tốt hơn ở25/25 cả hai lượt, CPU23/23 đủ coverage. Không suy ra browser,
render hoặc security parity từ hợp đồng headless này.

Cold Obscura: Rook875/875 output đúng, Obscura525/875;15 tác vụ chung, Rook p50
thấp hơn ở1/15. Warm hai lượt: Rook2720 và Obscura1020 workflow đúng; p50 tốt hơn
ổn định3/6, p95 4/6, CPU/RSS 6/6, throughput4/6 profile chung. form-timer/keyboard-timer
có p95 và throughput chậm hơn cả hai lượt; form-timer/fetch-fragment p50 trái chiều.
Whole-version A/B zero-header p5014,6230 ->14,6622ms, sampled RSS17,2031 ->17,9844MiB;
không suy ra chi phí guard riêng, tối ưu tốc độ riêng hay thắng browser tổng thể.

Giữ đúng pair đã đo,118 evidence JSON cộng validation,9 visual và4 embedded
slices đã kiểm hash sau cleanup. Dọn3.852.261.169 byte logic/10.288 file output
sinh lại được; không có path chưa nhận diện bị xóa, target không còn và không
còn runtime sở hữu. Toàn bộ source/interpreter nghiên cứu được giữ nguyên.
Goal vẫn active. Tiếp theo: đo riêng sampler/khóa và timer variance, tiếp tục hard
native/global quotas, heap sandbox, sustained fuzz/audit và các gate release/
desktop/compatibility còn mở. Không đánh dấu R5/R7/R8 hoặc full goal complete.

## Checkpoint đã chốt 0.56

Có compile-time startup profiler bằng Rust, build pair riêng gắn với cùng source
đóng băng.180 workflow/trace đúng, bản thường compile bỏ marker; giữ nguyên policy
sandbox trước exec và network/TLS authority. Prototype native activation ở đầu
worker không được đưa vào bản chính: latency sơ bộ chỉ giảm nhẹ ở zero-delay,
RSS tăng khoảng 3 MiB và trusted bootstrap boundary thay đổi. Giữ patch nghiên cứu
không link và toàn bộ observations/outliers. Xem [STARTUP-PROFILE.md](STARTUP-PROFILE.md).

722 input đóng băng,306 Rust tests,157 lệnh chức năng, cả hai cấu hình Clippy
và52 kiểm tra sau cleanup đã qua. Hai lượt Chrome/Firefox:12.750 workflow đúng,
150 browser/profile đóng sạch; p50/p95/RSS/throughput25/25 ở cả hai lượt, CPU23/23
đủ coverage. Cùng25 task/41 body pins; không đổi output/settle/config để tạo win.
Cold Obscura vẫn0/15 p50 tốt hơn. Warm p50 5/6, p95 6/6, CPU/RSS 6/6 và throughput 5/6;
form-timer p50 trái chiều, keyboard-timer throughput chậm hơn cả hai lượt.
Không suy ra tối ưu do riêng0.56 hoặc browser/security parity.

Giữ đúng pair đã đo,116 evidence JSON cộng validation,9 visual và4 embedded
slices được kiểm hash sau cleanup. Dọn 3.863.678.362 byte logic của target/log sinh lại được,
không xóa path chưa nhận diện; target không còn, không còn runtime sở hữu.
Goal vẫn active; hard CPU/RSS/native isolation, heap sandbox, sustained fuzz/audit,
release signing/updates, desktop và compatibility rộng vẫn chưa đạt. Tiếp theo:
phân rã thêm cold startup mà giữ isolation, cùng các gate resource/security và
traversal/framework compatibility còn mở.

## Checkpoint đã chốt 0.55

Đã triển khai public URL/linked URLSearchParams và sửa parser Rust dùng chung
với broker. Toàn bộ1274 data cases WPT đã pin và36 API cases chạy qua ba engine;
Rook khớp1310 kỳ vọng chuẩn, Chrome/Firefox giữ các khác biệt riêng.24 native
checks xác minh data-only URL, network/cookie/session authority, byte/object/
operation/output quotas và recovery. AI URL-builder gửi POST thật.

717 file input đóng băng,306 Rust tests,156 lệnh chức năng (gồm ba HTTPS
workflows) và51 kiểm tra sau cleanup đã qua. Hai lượt reference có12.750
workflow đúng,150 browser/profile đóng sạch. Các metric thiếu coverage hoặc
trái chiều vẫn được ghi riêng. Cold Obscura vẫn0/15 p50 tốt hơn; warm latency
4/6 ổn định, throughput/CPU/RSS6/6. Chưa hoàn thành goal hoặc R7.

Giữ nguyên24 tác vụ/40 HTTP body pins trước đó và thêm một tác vụ URL, không
thay kỳ vọng hoặc giảm công việc để tạo số đẹp. Xem [URL.md](URL.md),
[validation](VALIDATION.md) và [reference methodology](REFERENCE-BROWSERS.md).
Ưu tiên tiếp theo là tìm nguyên nhân cold startup và variance bằng profiling
trên process sở hữu, giữ nguyên correctness/isolation; rồi mở rộng traversal,
frameworks, hard quotas/fuzz và các gate production còn thiếu.

## Checkpoint đã chốt 0.54

Checkpoint 0.54 thêm same-document History/Location bằng Rust, clone state qua
V8 và cập nhật URL có ACK từ broker. AI có thể đi route, lấy refs mới và gửi
form tương đối mà giữ nguyên realm. 50 ca được chạy trên ba engine; hai khác
biệt getter exception của Firefox được ghi riêng. 40 native checks kiểm quyền
URL/cookie/resource, quota, stale refs lúc idle và Reset FIFO. Cross-document
history, BFCache, full SPA/WebIDL và hard native quotas vẫn mở.
Xem [HISTORY.md](HISTORY.md) và [validation](VALIDATION.md).
301 Rust tests, 152 lệnh chức năng và 49 post-clean checks đã qua. Hai lượt
24 tác vụ có 12.240/12.240 workflow đúng; goal vẫn active và R7 chưa hoàn tất.

Tham chiếu Chrome CDP/Firefox BiDi giữ đủ 23 tác vụ và 39 resource pins cũ,
thêm một tác vụ route History. Hai lượt độc lập kiểm output, body HTTP, CPU
toàn process tree, RSS và cleanup. Chỉ kết luận theo từng tác vụ/metric đủ
coverage; không suy thành browser/render/security parity hoặc hoàn tất R7.
Xem [REFERENCE-BROWSERS.md](REFERENCE-BROWSERS.md).

Checkpoint 0.52 khởi động worker/V8 song song document IO qua launcher sandbox
giữ nguyên. Chỉ CLI chuẩn bị page dùng mode sớm; session AI trống giữ lazy V8.
510 workflow A/B/516 HTTP requests và năm gate overlap/cookie/cleanup bổ sung.
Xem [STARTUP-OVERLAP.md](STARTUP-OVERLAP.md).

Checkpoint 0.51 bỏ platform verifier không dùng bằng bản vá ba file trên Reqwest
0.13.5 đã pin; broker vẫn truyền cấu hình Rustls/root Mozilla như trước. Thiếu
cấu hình sẽ fail closed. Hai gate Rust kiểm TLS 1.2/1.3 hợp lệ và ba loại chứng
chỉ bị từ chối trước HTTP. Xem [TRANSPORT-TLS.md](TRANSPORT-TLS.md).
Kết quả RAM/latency chỉ được chốt từ các lượt benchmark đã freeze.

Checkpoint 0.50 thêm ảnh JS build-only, context trống và DOM/Fetch riêng trong
cùng ảnh cho toàn process. Mỗi trang vẫn có isolate/Rust host mới; callback
gắn riêng, proxy Window được rehydrate trước page code. Bốn gate Rust và 21
MCP probes kiểm compatibility, authority, realm/vault, CSP và callback hiện tại.
Xem [BOOTSTRAP-SNAPSHOT.md](BOOTSTRAP-SNAPSHOT.md). Kết quả benchmark chính thức
được ghi riêng sau khi kiểm tra đầy đủ, không suy từ thử nghiệm trước freeze.

Checkpoint 0.49 thêm truyền script lớn có quota 2 MiB/file, 8 MiB/trang, không tăng
frame 512 KiB hay source AI 64 KiB. 12 output HTTP chung Chrome và 9 authority probes
kiểm bundle Lodash nguyên bản, AI POST, cookie lane và quota/recovery.
Xem [SCRIPT-STREAMING.md](SCRIPT-STREAMING.md); benchmark được chạy riêng.

Checkpoint0.48 thêm charset cho script thường, ES/JSON module và CSS/import,
SRI trên representation bytes trước giải mã, cùng metadata riêng broker/worker.
141 ca HTTP,140 output chung Chrome;34 authority probes và AI POST phụ thuộc
legacy script/CSS. Bộ141 ca giống nhau:0.47 đạt7,0.48 đạt141 native outputs.
Xem [RESOURCE-ENCODING.md](RESOURCE-ENCODING.md), [VALIDATION.md](VALIDATION.md).
Parser restart/document.write, full HTML/CSS/WebIDL, frame contexts, desktop,
hard resource isolation, fuzz/audit và release/update vẫn còn mở. Goal active.

## Ghi chú các checkpoint trước

- Checkpoint0.27 có Rust normal-flow/block/inline/flex layout, real-font wrap/bidi,
  DOMRect/client rectangles/hit subset và trusted passive SVG export. Có 60 layout
  cases (59 shared Chrome),14 geometry API cases,37 native quota/isolation checks
  và29 decoder probes. Xem LAYOUT.md; full paint/raster/GUI còn mở.

- Rust bounded HTML subset/tree/DOM và V8 bindings đã hoạt động.
- CSS core Rust có inline style sheets/attributes, cascade/inheritance/custom vars
  và CSSOM/computed-style subset cho 82 longhands. Corpus 54 ca, 52 output chung
  Chrome; 17 native state/quota/recovery checks. Có typed external CSS/@import broker: 36 HTTP cases, 35 output chung Chrome,
  policy/quota/ref probes riêng. Normal-flow layout/SVG subset đã có, xem LAYOUT.md.
- Native AI viewport1..16384/session persistence, viewport units, media/@media/MQL đã có.
  65 Chrome output cases và25 native authority/quota checks; full geometry/render còn thiếu.
- Mở HTTP/HTTPS từ broker có URL/IP/DNS pin/redirect/TLS/body bounds; worker
  thực thi mã trang vẫn không có mạng/file/process authority.
- API AI stdio có session sống, navigate/load/snapshot/evaluate/click/fill/focus/press_key/type_text/select_text/wait/
  extract/close. Ref gắn randomized broker run/session/document/revision/epoch,
  hết hạn khi có page operation mới; native checks trước action và cleanup EOF.
- Có native Rust MCP stdio với mười sáu tools qua cùng broker/session/refs.
  Protocol lifecycle, object-only params, escaping/framing và EOF/reap được kiểm.
- Native focus/control keys, capture/target/bubble/passive/once và private event
  state đã có. Corpus 31 output chung Chrome + hai policy differences; 55 MCP
  checks kiểm target/ref, reentrant handlers, SSRF và deadline/recovery.
- Native UTF-16 text controls/selection, beforeinput/input/default editing và
  change-on-blur đã có. 35 real Chrome keyboard cases, 34 selection cases (một
  reference difference), 46 MCP checks, 1.000 malformed UTF-16 invariant samples.
  Snapshot password value/selection và attrs/selectors dựa trên null namespace.
- Native scalar forms đã có owner động, FormData/SubmitEvent/formdata/reset,
  required/custom validity và GET/POST URL-encoded/plain/multipart qua broker.
  POST origin/redirect/body được kiểm; file/image/dirname/target khác chưa hỗ trợ.
  38 owned form cases (36 cùng Chrome, hai reference differences), 43 actual
  HTTP/policy checks và 3.000-radio aggregate case đã qua. Full constraints/HTML5/
  WebIDL/task semantics còn mở; xem FORMS.md.
- Agent theo navigation do trang yêu cầu qua broker, tối đa bốn bước/call. Mỗi
  navigation attempt hủy realm cũ trước fetch; lỗi không giả thành tải thành công.
- Classic external/defer scripts có resumable parser + broker handshake, kiểm
  MIME/mixed content/CORS/CORP/SRI. CSP conservative policy chặn thêm eval/Function,
  string timers và Wasm compilation. Async và dynamic classic scripts đã có;
  static/dynamic modules, live exports/cycles/TLA và native per-realm map đã có.
  46 module + 49 import-map/order + 24 JSON contracts, 44 native isolation
  assertions; các khác biệt Chrome được ghi riêng, full policy còn thiếu, xem MODULES.md.
- Rust event loop chạy timer/script IO khi AI idle, chờ deadline/input thay vì
  polling. Native wait, async/dynamic loading, generation cancellation, ordered classic/module
  async=false và synchronous inline insertion đã có. Ref được kiểm sau mutation.
- Fragment parsing/serialization Rust, innerHTML/outerHTML/insertAdjacentHTML,
  template.content/DocumentFragment, native inert script và atomic bounds đã có.
  Corpus 60 ca khớp Chrome; stale-ref/quota recovery có hai ca riêng.
- Native variadic ParentNode/ChildNode và replaceChild đã có, Text/Comment wrappers,
  quota journal và script/post-connection policy. Corpus 55 ca theo expected chuẩn,
  51 cùng output Chrome và bốn declared differences; 13 checks ref/quota/CSP riêng.
- Character references dùng đủ 2.231 WHATWG spellings trong decoder Rust, đúng
  attribute ambiguity/numeric mapping; 43 Chrome output cases và 15 authority checks.
  V8 background pool đặt hai worker, vẫn protected default platform và OS sandbox.
- Namespace/ordered attributes và SVG/MathML parser contexts đã có; 48 Rook
  standard cases, 46 cùng Chrome và hai declared differences, 22 authority checks.
  Chưa foreign scripts/full render/XML documents hoặc full HTML5; xem NAMESPACES.md.
- Navigator subset báo UA Rook, HTTP/JS language đồng nhất, brands và capability
  flags; watchdog một thread/realm, DNS pool lazy/shared.
- Fetch Request/body/headers/POST, URLSearchParams, scalar FormData, Response và
  AbortSignal đã có; broker kiểm CORS preflight/cache/redirect/SSRF, native guards,
  upload quotas và cancellation trước body send. 32 API cases cùng Chrome,
  43 Rook transport/policy checks và 39 Chrome reference checks. Streams/durable cookie profiles/
  full Fetch vẫn còn thiếu; xem FETCH.md.
- IPC thêm request ID, bounded event credit, kill/reap ngay khi protocol/stdio
  vi phạm; native probes kiểm replay/event flood/stderr và quyền OS.
- Có E2E checks mới cho idle/script IO, Chrome oracle mười lăm workload và benchmark
  cold CLI hai mươi hai task với Obscura v0.2.9; có thêm fragment/template task.
  Goal rộng vẫn chưa đạt.

Lỗi MQL raw query/canonical rounding0.21 đã sửa; regression và native probe kiểm
nhất quán với stylesheet trước/sau resize. Font shorthand/reset19 và variants/synthesis
đã có native state. Font Noto có pin/OFL và shaping/metrics Rust đã nối Canvas2D
measurement-only; có normal-flow geometry/SVG outline export; web font loading/full paint còn thiếu. Xem FONTS.md và TEXT-METRICS.md.

Checkpoint0.27 nối used-font vào normal-flow block/inline geometry và SVG outline export. Inline-block có shrink-to-fit/baseline/wrap và native intrinsic cache. Flex có row/column/reverse/wrap/grow/shrink/alignment subset. Tiếp tục block-in-inline, full flex/grid/table, paint ordering, full images/web fonts, scrolling và native raster/desktop; giữ correctness/resource gates.
Các yêu cầu dưới đây vẫn bắt buộc trước khi hoàn thành goal.

## Phần tiếp tục bắt buộc

1. Hoàn thiện email/numeric/specialized input models, IME/Tab/modifiers, trusted gesture, frame/isolated agent world và
   trạng thái async; giữ stale-ref/native target checks xuyên mọi API mới.
   Native scalar association/GET/POST đã có; full constraint validation, file,
   image, dirname, browsing contexts và scheduling còn thiếu.
   Text/selection subset đã có; full WebIDL/global UTF-16/task semantics còn thiếu.
   Focus/control-key subset và capture events đã có, còn hai declared focus-policy
   differences với Chrome; xem INTERACTION.md.
2. Mở rộng navigation/subresource/origin model. CLI open một lần còn trả pending
   navigation; agent đã theo đích qua broker, chưa có full frame/history model.
3. Mở rộng import maps/JSON module conformance và CSS/Wasm module types/full module policies, full Fetch/streams/credentials/XHR jobs, V8 platform foreground tasks,
   durable cookie/storage/full origin model;
   HTML5 insertion modes/tokenizer/selectors/WebIDL cần tăng độ đúng bằng WPT.
   insertAdjacentHTML/Navigator/ParentNode/ChildNode đã có. Live Example Domain
   đã qua SVG foreign-content fragment gap. Namespace/SVG/MathML subset đã có;
   cần full-document table insertion modes/tokenizer, fragment/adoption semantics
   và WebIDL/foreign scripting đầy đủ.
4. Hoàn thiện navigation tự chạy khi idle, history/frame và job scheduler;
   benchmark warm/concurrency và corpus rộng hơn; dùng khoảng cách đo được
   để tối ưu. Hai mươi ba fixture chưa chứng minh thay thế Obscura hay web thực tế đầy đủ.
   Binary Obscura v0.2.9 đã kiểm tra có MCP stdio cho navigate/snapshot/click/fill/
   evaluate/wait và tab isolation; dùng API đó để xây warm workflow benchmark
   cùng output, bên cạnh cold CLI và version A/B. Warm harness có bốn profile gốc
   form/timer, Fetch/fragment, link navigation và keyboard/timer; báo correctness và các track
   timing/CPU, sampled tree RSS, serial throughput riêng. Có thêm selection/typing
   capability diagnostic: Obscura browser_type append contract khác Rook replacement,
   nên metric so sánh bị loại nếu output khác. Có thêm Request POST/preflight/cache diagnostic: Obscura gửi
   thêm OPTIONS và thiếu bodyUsed trong output; không tính speed win. Có profile native POST kiểm actual
   request method/Content-Type/Origin/ordered fields và fresh document. Chỉ dùng
   metric khi cùng output và đủ gate. Kết quả hiện tại ở benchmark docs.
5. Hard RSS/native/ArrayBuffer/CPU controls, V8 heap sandbox source build, OS
   production sandbox đa nền tảng, fuzz/sanitizers/independent review.
6. Mở rộng CSSOM/cascade, external typed CSS broker đã có; tiếp tục layout/render/hit testing, graphics/media/accessibility/platform/UI và
   release/update/notice gates trước khi tuyên bố browser production/thay Chrome.

Không có blocking condition cần user giải quyết ở checkpoint này. Tiếp tục làm
goal, không hỏi lại quyền cho công việc đã được giao và không tự pause goal.

Checkpoint0.27 adds real raster decode, native Image lifecycle/replaced layout and
passive PNG-in-SVG. This advances R4; production security, native raster/desktop,
WPT/fuzz/audit and broader Firefox/Chrome compatibility remain required. Image
capability failures never qualify as a performance win. See IMAGES.md.

Checkpoint0.28 adds original native CPU PNG paint, bounded immutable frame/chunk
transport and native revision-bound point activation with MouseEvent coordinates.
This advances screenshot/visual AI control, without completing desktop/full paint,
origin/platform/gesture behavior or production security. See RASTER.md.

Checkpoint0.29 adds native root/nested scroll and rectangular clipping, shared
DOMRect/hit/PNG projection, view-epoch activation checks and twentieth AI tool.
At checkpoint0.29, HTTPS Example Domain SVG/group opacity paint was unsupported
and honestly recorded. Checkpoint0.30 implements the required native subset and
passes the actual HTTPS PNG/scroll smoke. Continue broader vector/paint fidelity,
wider sites, platform and production
security work; root/nested scroll does not complete the browser goal.

Mốc0.30 bổ sung inline SVG/layers bằng Rust, native shape click và actual HTTPS
PNG/scroll smoke. Full goal vẫn active; cần mở rộng CSS/SVG/render, website coverage,
hard resource isolation, audit/fuzz/WPT, đóng gói/cập nhật và comparative performance
đạt đúng điều kiện. Xem VECTORS.md và validation.json cho bằng chứng có giới hạn.

Checkpoint0.31 adds native current-focus Tab/Shift+Tab, per-press modifiers and
selection extension with CSS/native-identity guards. See [KEYBOARD-NAVIGATION.md](KEYBOARD-NAVIGATION.md)
for the actual API, Chrome transport configuration, lifetime bounds and remaining
focus/platform limitations. The full browser goal remains active.

Checkpoint0.32 adds native form value/state layout/paint, masked passwords,
clipped widget text and pointer focus/Space defaults. See [WIDGETS.md](WIDGETS.md)
for theme/configuration differences, bounds and still unsupported UI. This does
not complete widget/input/paint/platform/security or the full browser goal.

Checkpoint 0.33 adds current native label/control association and cancellable
semantic/point activation with native focus and interactive-descendant guards.
See [LABELS.md](LABELS.md) for actual reference/authority scope and missing APIs.
This does not complete web compatibility, accessibility, production isolation or
the full browser goal.

Checkpoint 0.34 adds build-only embedded V8 code caches for the original DOM,
navigator and Fetch bootstraps. No page/context/DOM/host state is serialized.
See [STARTUP-CACHE.md](STARTUP-CACHE.md) for current A/B, resource tradeoffs and
source fallback scope. The complete browser/security/platform goal stays active.

Kết quả đo 0.49: p50 tốt hơn cả hai lượt trên 3/6 profile chung; 0/6 đồng thời
thắng p50/p95/throughput cả hai lượt. RSS toàn cây process cao hơn 6/6 mỗi lượt;
cold 0/14 có p50 tốt hơn. Fresh-realm A/B chậm hơn ở sample hiện tại, chưa có
bằng chứng nguyên nhân. Giữ goal active và tiếp tục điều tra/tối ưu hiệu năng.

Kết quả 0.50 đã đo: fresh-realm A/B p50 1.692 -> 1.180 ms,
p95 1.946 -> 1.330 ms. 4/6 profile chung thắng p50/p95/throughput cả
hai lượt độc lập; RSS vẫn cao hơn 6/6 mỗi lượt, cold 0/14 có p50 tốt hơn.
Giữ goal active; tiếp tục điều tra RAM, form-timer/keyboard-timer và mở rộng
compatibility, hard isolation, fuzz/audit, desktop/release theo goal đầy đủ.

Kết quả 0.51 đã chốt: RSS toàn cây thấp hơn và CPU thấp hơn ở6/6 profile chung
trong cả hai lượt độc lập.5/6 profile đồng thời tốt hơn p50/p95/throughput;
keyboard-timer còn thua p95/throughput. Cold start vẫn 0/14 có p50 tốt hơn.
295 Rust tests,143 lệnh kiểm tra và ba public workflows qua. Giữ goal active;
tiếp tục cold-start, keyboard-timer, compatibility và các gate production.

Kết quả 0.52: 295 Rust tests, 144 lệnh kiểm tra và ba public workflows qua.
Hai lượt warm: 6/6 profile chung tốt hơn p50/p95/throughput/CPU/RSS; đây là
quan sát theo scope, không quy nguyên nhân warm keyboard cho thay đổi CLI.
Cold vẫn 0/14 thắng p50. A/B header trễ 25/100 ms có p50 52,0 -> 39,6 và
141,2 -> 118,4 ms, RSS peak tăng 0,36/0,28 MiB; session AI trống giữ mức RSS
chẩn đoán cũ sau sửa prototype. Goal đầy đủ vẫn active; tiếp tục compatibility,
đối chiếu browser và hard isolation/fuzz/audit/desktop/release.
